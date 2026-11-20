//! The history of a thread's goal, which Codex does not keep.
//!
//! Codex holds one goal per thread and deletes it on clear. Its `thread/read`
//! projection has no goal items either. Without these rows, a cleared goal
//! leaves nothing in the transcript to say what the thread was working
//! towards, and an active one gives no sign of when it was set.
//!
//! Codex reports the goal again after every turn's usage accounting and on
//! every resume, so a row is written only when the goal itself changes. That
//! means a new goal, a new objective, a new status or a new budget. Spend alone
//! is never a change.

use serde_json::Value;
use turso::{params, Database};

use super::db;
use crate::util::time::unix_millis;

/// One recorded change to a thread's goal.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GoalEvent {
    /// Position in the thread's goal history, starting at 1.
    pub(crate) seq: i64,
    /// The turn the change happened in. `None` when it happened between turns.
    pub(crate) turn_id: Option<String>,
    /// The item streamed in `turn_id` just before the change, if any.
    pub(crate) after_item_id: Option<String>,
    /// For a change between turns: the latest turn the journal had seen.
    pub(crate) after_turn_id: Option<String>,
    /// `set`, `edited`, `budget`, `cleared`, or the status the goal moved to.
    pub(crate) change: String,
    /// The goal after the change. A `cleared` event keeps the goal as it was
    /// last recorded, so its objective can still be read.
    pub(crate) goal: Value,
    /// Unix milliseconds.
    pub(crate) recorded_at: i64,
}

/// Where a change happened, worked out by the journal from the stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GoalPlacement {
    pub(crate) turn_id: Option<String>,
    pub(crate) after_item_id: Option<String>,
    pub(crate) after_turn_id: Option<String>,
}

/// What moving from the last recorded event to `next` amounts to, or `None`
/// when nothing a reader would notice changed. `next` is `None` for a clear.
///
/// Mirrored by `goalChange` in `src/lib/thread/goalHistory.ts`, which
/// draws the same markers live; keep the two in step.
pub(crate) fn goal_change(
    prev: Option<(&str, &Value)>,
    next: Option<&Value>,
) -> Option<&'static str> {
    let live = prev
        .filter(|(change, _)| *change != "cleared")
        .map(|(_, goal)| goal);
    let Some(next) = next else {
        return live.map(|_| "cleared");
    };
    let Some(prev) = live else {
        return Some("set");
    };
    // Absent and `null` mean the same thing (no budget, say).
    let differs =
        |key: &str| prev.get(key).unwrap_or(&Value::Null) != next.get(key).unwrap_or(&Value::Null);
    let both_have = |key: &str| prev.get(key).is_some() && next.get(key).is_some();
    if both_have("createdAt") && differs("createdAt") {
        return Some("set");
    }
    if differs("objective") {
        return Some("edited");
    }
    if differs("status") {
        return next
            .get("status")
            .and_then(Value::as_str)
            .and_then(status_change);
    }
    if differs("tokenBudget") {
        return Some("budget");
    }
    None
}

/// The `change` a status move is recorded under. A status this app does not
/// know is still a change, but under a name it can label.
fn status_change(status: &str) -> Option<&'static str> {
    Some(match status {
        "active" => "active",
        "paused" => "paused",
        "blocked" => "blocked",
        "usageLimited" => "usageLimited",
        "budgetLimited" => "budgetLimited",
        "complete" => "complete",
        _ => "status",
    })
}

/// Record `next` (or a clear, when `None`) if it changes the goal. Returns the
/// event written, if any. Run through the journal's ordered writer, so the
/// latest row it compares against is never a write still in flight.
pub(crate) async fn record_goal_change(
    database: &Database,
    thread_id: &str,
    next: Option<&Value>,
    placement: &GoalPlacement,
) -> Result<Option<GoalEvent>, String> {
    let connection = db::conn(database)?;
    let latest = db::one(
        &connection,
        "SELECT seq, change, goal FROM thread_goal_events
         WHERE thread_id = ? ORDER BY seq DESC LIMIT 1",
        (thread_id,),
        |row| {
            Ok((
                db::int(row, 0)?,
                db::text(row, 1)?,
                parse_goal(&db::text(row, 2)?)?,
            ))
        },
    )
    .await?;
    let prev = latest
        .as_ref()
        .map(|(_, change, goal)| (change.as_str(), goal));
    let Some(change) = goal_change(prev, next) else {
        return Ok(None);
    };
    let goal = match next {
        Some(goal) => goal.clone(),
        // A clear always has a previous goal: `goal_change` said so.
        None => latest
            .as_ref()
            .map(|(_, _, goal)| goal.clone())
            .unwrap_or(Value::Null),
    };
    let event = GoalEvent {
        seq: latest.as_ref().map_or(1, |(seq, _, _)| seq + 1),
        turn_id: placement.turn_id.clone(),
        after_item_id: placement.after_item_id.clone(),
        after_turn_id: placement.after_turn_id.clone(),
        change: change.to_string(),
        goal,
        recorded_at: unix_millis(),
    };
    let stored = serde_json::to_string(&event.goal).map_err(|error| error.to_string())?;
    db::exec(
        &connection,
        "INSERT INTO thread_goal_events(thread_id, seq, turn_id, after_item_id, after_turn_id, change, goal, recorded_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            thread_id,
            event.seq,
            event.turn_id.as_deref(),
            event.after_item_id.as_deref(),
            event.after_turn_id.as_deref(),
            event.change.as_str(),
            stored,
            event.recorded_at
        ],
    )
    .await?;
    Ok(Some(event))
}

pub(crate) async fn read_goal_events(
    database: &Database,
    thread_id: &str,
) -> Result<Vec<GoalEvent>, String> {
    let connection = db::conn(database)?;
    db::rows(
        &connection,
        "SELECT seq, turn_id, after_item_id, after_turn_id, change, goal, recorded_at
         FROM thread_goal_events WHERE thread_id = ? ORDER BY seq",
        (thread_id,),
        |row| {
            Ok(GoalEvent {
                seq: db::int(row, 0)?,
                turn_id: db::opt_text(row, 1)?,
                after_item_id: db::opt_text(row, 2)?,
                after_turn_id: db::opt_text(row, 3)?,
                change: db::text(row, 4)?,
                goal: parse_goal(&db::text(row, 5)?)?,
                recorded_at: db::int(row, 6)?,
            })
        },
    )
    .await
}

fn parse_goal(stored: &str) -> Result<Value, String> {
    serde_json::from_str(stored).map_err(|error| format!("Could not parse stored goal: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::open;
    use serde_json::json;

    fn goal(objective: &str, status: &str) -> Value {
        json!({"objective": objective, "status": status, "createdAt": 1, "tokensUsed": 0})
    }

    #[test]
    fn spend_alone_is_not_a_change() {
        let before = goal("Ship it", "active");
        let mut after = before.clone();
        after["tokensUsed"] = json!(900);
        after["timeUsedSeconds"] = json!(40);
        after["updatedAt"] = json!(99);
        assert_eq!(goal_change(Some(("set", &before)), Some(&after)), None);
    }

    #[test]
    fn names_each_kind_of_change() {
        let base = goal("Ship it", "active");
        let prev = Some(("set", &base));
        assert_eq!(goal_change(None, Some(&base)), Some("set"));
        assert_eq!(
            goal_change(prev, Some(&goal("Ship it", "paused"))),
            Some("paused")
        );
        assert_eq!(
            goal_change(prev, Some(&goal("Ship it", "complete"))),
            Some("complete")
        );
        assert_eq!(
            goal_change(prev, Some(&goal("Ship it", "weird"))),
            Some("status")
        );
        assert_eq!(
            goal_change(prev, Some(&goal("Ship it faster", "active"))),
            Some("edited")
        );
        let mut budget = base.clone();
        budget["tokenBudget"] = json!(5000);
        assert_eq!(goal_change(prev, Some(&budget)), Some("budget"));
        let mut replaced = goal("Ship it", "active");
        replaced["createdAt"] = json!(2);
        assert_eq!(goal_change(prev, Some(&replaced)), Some("set"));
        assert_eq!(goal_change(prev, None), Some("cleared"));
    }

    #[test]
    fn a_clear_needs_a_goal_to_clear() {
        let base = goal("Ship it", "active");
        assert_eq!(goal_change(None, None), None);
        assert_eq!(goal_change(Some(("cleared", &base)), None), None);
        assert_eq!(
            goal_change(Some(("cleared", &base)), Some(&base)),
            Some("set")
        );
    }

    #[tokio::test]
    async fn records_changes_and_keeps_the_objective_of_a_cleared_goal() {
        let directory = tempfile::tempdir().unwrap();
        let database = open(directory.path()).await.unwrap();
        let in_turn = GoalPlacement {
            turn_id: Some("turn-1".into()),
            after_item_id: Some("item_1".into()),
            after_turn_id: None,
        };
        let between = GoalPlacement {
            after_turn_id: Some("turn-1".into()),
            ..GoalPlacement::default()
        };
        let active = goal("Ship it", "active");
        let mut spent = active.clone();
        spent["tokensUsed"] = json!(400);
        for (next, placement) in [
            (Some(&active), &between),
            (Some(&spent), &in_turn),
            (Some(&spent), &in_turn),
            (Some(&goal("Ship it", "complete")), &in_turn),
            (None, &between),
            (None, &between),
        ] {
            record_goal_change(&database, "t1", next, placement)
                .await
                .unwrap();
        }
        let events = read_goal_events(&database, "t1").await.unwrap();
        let changes: Vec<_> = events.iter().map(|event| event.change.as_str()).collect();
        assert_eq!(changes, ["set", "complete", "cleared"]);
        assert_eq!(events[1].turn_id.as_deref(), Some("turn-1"));
        assert_eq!(events[1].after_item_id.as_deref(), Some("item_1"));
        assert_eq!(events[2].after_turn_id.as_deref(), Some("turn-1"));
        assert_eq!(events[2].goal["objective"], "Ship it");
        assert_eq!(events[2].goal["status"], "complete");
        assert_eq!(
            events.iter().map(|event| event.seq).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        assert!(read_goal_events(&database, "t2").await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn goal_history_follows_forks_rollbacks_and_deletes() {
        let directory = tempfile::tempdir().unwrap();
        let database = open(directory.path()).await.unwrap();
        let place = |turn: Option<&str>, after: Option<&str>| GoalPlacement {
            turn_id: turn.map(Into::into),
            after_item_id: None,
            after_turn_id: after.map(Into::into),
        };
        let steps = [
            (Some(goal("Ship it", "active")), place(None, None)),
            (Some(goal("Ship it", "paused")), place(Some("turn-1"), None)),
            (Some(goal("Ship it", "active")), place(None, Some("turn-2"))),
        ];
        for (next, placement) in &steps {
            record_goal_change(&database, "t1", next.as_ref(), placement)
                .await
                .unwrap();
        }

        crate::storage::copy_thread_items(&database, "t1", "fork")
            .await
            .unwrap();
        assert_eq!(read_goal_events(&database, "fork").await.unwrap().len(), 3);

        // Rolling turn-2 back drops what followed it; the rest stays.
        crate::storage::retain_thread_turns(&database, "t1", &["turn-1".to_string()])
            .await
            .unwrap();
        let kept: Vec<_> = read_goal_events(&database, "t1")
            .await
            .unwrap()
            .into_iter()
            .map(|event| event.change)
            .collect();
        assert_eq!(kept, ["set", "paused"]);

        crate::storage::delete_thread_items(&database, "t1")
            .await
            .unwrap();
        assert!(read_goal_events(&database, "t1").await.unwrap().is_empty());
        assert_eq!(read_goal_events(&database, "fork").await.unwrap().len(), 3);
    }
}
