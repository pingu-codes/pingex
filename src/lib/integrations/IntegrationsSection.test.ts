import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { IntegrationsList, McpServerStatus } from "$lib/types";

const listIntegrations = vi.fn();
const listMcpServerStatus = vi.fn();
const mcpOauthLogin = vi.fn();
const setMcpEnabled = vi.fn();
const setSkillEnabled = vi.fn();
const setIntegrationEnabled = vi.fn();
const removeMcpServer = vi.fn();
const saveMcpServer = vi.fn();
const readSkill = vi.fn();
const createSkill = vi.fn();
const deleteSkill = vi.fn();
const revealInFinder = vi.fn();
const openInZed = vi.fn();
const openExternalUrl = vi.fn();
const copyText = vi.fn();

vi.mock("$lib/services/api", () => ({
  listMcpServerStatus: () => listMcpServerStatus(),
  saveMcpServer: (input: unknown) => saveMcpServer(input),
  createSkill: (input: unknown) => createSkill(input),
}));
vi.mock("$lib/services/homeRouting", () => ({
  commands: {
    listIntegrations: (...args: unknown[]) => listIntegrations(...args),
    setIntegrationEnabled: (...args: unknown[]) => setIntegrationEnabled(...args),
    mcpOauthLogin: (name: string) => mcpOauthLogin(name),
    setMcpEnabled: (name: string, enabled: boolean) => setMcpEnabled(name, enabled),
    setSkillEnabled: (...args: unknown[]) => setSkillEnabled(...args),
    removeMcpServer: (name: string) => removeMcpServer(name),
    readSkill: (path: string) => readSkill(path),
    deleteSkill: (path: string) => deleteSkill(path),
    revealInFinder: (path: string) => revealInFinder(path),
    openInZed: (path: string) => openInZed(path),
    openExternalUrl: (url: string) => openExternalUrl(url),
    copyText: (text: string) => copyText(text),
  },
}));

import { closeAllDialogs } from "$lib/app/dialogs.svelte";
import DialogHost from "$lib/components/DialogHost.svelte";
import IntegrationsSection from "$lib/integrations/IntegrationsSection.svelte";
import { MCP_OAUTH_TIMEOUT_SECS } from "$lib/integrations/integrationsHelpers";
import { mcpStatus, skillsStatus } from "$lib/services/codexEvents.svelte";

/** The section plus the host its add/edit dialogs open in. */
function renderWithDialogs() {
  render(DialogHost);
  return render(IntegrationsSection, {});
}

it("updates an open list when skills change", async () => {
  render(IntegrationsSection);
  await screen.findByText("code-reviewer");
  const next = fixture();
  next.skills.push({ ...next.skills[0], name: "unslop", path: "/skills/unslop/SKILL.md" });
  listIntegrations.mockResolvedValue(next);
  skillsStatus.nonce += 1;
  expect(await screen.findByText("unslop")).toBeInTheDocument();
});

it("drops an inventory read that a newer one overtook", async () => {
  render(IntegrationsSection);
  await screen.findByText("code-reviewer");
  const withSkill = (name: string) => {
    const list = fixture();
    list.skills.push({ ...list.skills[0], name, path: `/skills/${name}/SKILL.md` });
    return list;
  };
  let answerSlow!: (list: IntegrationsList) => void;
  listIntegrations.mockReturnValueOnce(
    new Promise<IntegrationsList>((resolve) => {
      answerSlow = resolve;
    }),
  );
  skillsStatus.nonce += 1;
  await waitFor(() => expect(listIntegrations).toHaveBeenCalledTimes(2));
  listIntegrations.mockResolvedValueOnce(withSkill("fresh-skill"));
  skillsStatus.nonce += 1;
  expect(await screen.findByText("fresh-skill")).toBeInTheDocument();

  answerSlow(withSkill("stale-skill"));
  await new Promise((resolve) => setTimeout(resolve, 0));
  expect(screen.queryByText("stale-skill")).not.toBeInTheDocument();
  expect(screen.getByText("fresh-skill")).toBeInTheDocument();
});

function fixture(): IntegrationsList {
  return {
    mcpServers: [
      {
        name: "github",
        transport: "stdio",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-github"],
        url: null,
        envKeys: ["GITHUB_TOKEN"],
        bearerTokenEnvVar: null,
        enabled: true,
        scope: "global",
      },
      {
        name: "linear",
        transport: "http",
        command: null,
        args: [],
        url: "https://mcp.linear.app",
        envKeys: [],
        bearerTokenEnvVar: "LINEAR_API_KEY",
        enabled: false,
        scope: "global",
      },
    ],
    skills: [
      {
        name: "code-reviewer",
        path: "~/.codex/skills/code-reviewer/SKILL.md",
        scope: "user",
        description: "Review a diff for correctness.",
        enabled: true,
        displayName: null,
        shortDescription: null,
      },
      {
        name: "browser-use:browser",
        path: "~/.codex/plugins/cache/browser-use/skills/browser/SKILL.md",
        scope: "system",
        description: "Drive the in-app browser.",
        enabled: true,
        displayName: "Browser",
        shortDescription: null,
      },
    ],
    plugins: [],
    pluginsSupported: false,
    settings: {},
    errors: [],
  };
}

function statuses(): Record<string, McpServerStatus> {
  return {
    github: {
      name: "github",
      serverInfo: {
        name: "github-mcp",
        title: "GitHub",
        version: "1.4.0",
        description: "Issues and code search.",
        websiteUrl: "https://example.com/github-mcp",
      },
      resources: [{ uri: "github://repos/me/app/README.md", name: "README", mimeType: "text/markdown" }],
      resourceTemplates: [{ uriTemplate: "github://repos/{owner}/{repo}/issues/{n}", description: "One issue." }],
      tools: {
        create_issue: {
          name: "create_issue",
          description: "Open a new issue on a repository.",
          inputSchema: {
            type: "object",
            properties: {
              repo: { type: "string", description: "owner/name" },
              body: { type: "string" },
            },
            required: ["repo"],
          },
        },
      },
      authStatus: "unsupported",
    },
    linear: {
      name: "linear",
      serverInfo: null,
      tools: {},
      authStatus: "notLoggedIn",
    },
  };
}

const LOGIN = { authorizationUrl: "https://auth.linear.example/authorize?state=abc", loginId: "login-1" };

/** Deliver `mcpServer/oauthLogin/completed` the way the event store does. */
function complete(outcome: NonNullable<typeof mcpStatus.lastLogin>) {
  mcpStatus.lastLogin = outcome;
  mcpStatus.nonce += 1;
}

beforeEach(() => {
  vi.clearAllMocks();
  closeAllDialogs();
  skillsStatus.nonce = 0;
  mcpStatus.nonce = 0;
  mcpStatus.lastLogin = null;
  listIntegrations.mockResolvedValue(fixture());
  listMcpServerStatus.mockResolvedValue(statuses());
});

describe("IntegrationsSection", () => {
  it("searches descriptions and combines search with type filters", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection);
    await screen.findByText("code-reviewer");
    await user.type(screen.getByRole("searchbox", { name: "Search integrations" }), "CORRECTNESS");
    expect(screen.getByText("code-reviewer")).toBeInTheDocument();
    expect(screen.queryByText("GitHub")).not.toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "MCP" }));
    expect(screen.getByText("No matching integrations.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Clear search" }));
    expect(screen.getByText("GitHub")).toBeInTheDocument();
  });

  it("sends project overrides and reset without offering global mutations", async () => {
    const user = userEvent.setup();
    const data = fixture();
    data.settings["mcp:github"] = { inheritedEnabled: true, overrideEnabled: null, pluginId: null };
    listIntegrations.mockResolvedValue(data);
    setIntegrationEnabled.mockResolvedValue(data);
    render(IntegrationsSection, { projectPath: "/repo" });
    const control = await screen.findByRole("combobox", { name: "Setting for github" });
    expect(listIntegrations).toHaveBeenCalledWith(["/repo"], false);
    expect(screen.queryByRole("button", { name: "Add skill" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Edit" })).not.toBeInTheDocument();
    await user.selectOptions(control, "disabled");
    expect(setIntegrationEnabled).toHaveBeenLastCalledWith("mcp", "github", false, "/repo");
    await waitFor(() => expect(control).not.toBeDisabled());
    await user.selectOptions(control, "enabled");
    await waitFor(() => expect(control).not.toBeDisabled());
    await user.selectOptions(control, "inherit");
    expect(setIntegrationEnabled).toHaveBeenLastCalledWith("mcp", "github", null, "/repo");
  });

  it("says why a running server lists no tools", async () => {
    listMcpServerStatus.mockResolvedValue({
      ...statuses(),
      linear: { ...statuses().linear, authStatus: "unsupported", toolsError: "tools/list timed out" },
    });
    render(IntegrationsSection);

    expect(await screen.findByText("Couldn't list its tools: tools/list timed out")).toBeInTheDocument();
  });

  it("refreshes inventory and preserves rows when discovery fails", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection);
    await screen.findByText("code-reviewer");
    listIntegrations.mockRejectedValue(new Error("Discovery failed"));
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("Discovery failed")).toBeInTheDocument();
    expect(screen.getByText("code-reviewer")).toBeInTheDocument();
    expect(listIntegrations).toHaveBeenLastCalledWith([], true);
  });

  it("preserves skill rows after a partial discovery error", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection);
    await screen.findByText("code-reviewer");
    listIntegrations.mockResolvedValue({ ...fixture(), skills: [], errors: ["Skills: directory unavailable"] });
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText("Skills: directory unavailable")).toBeInTheDocument();
    expect(screen.getByText("code-reviewer")).toBeInTheDocument();
  });

  it("disables retained children when their parent is disabled during a partial refresh", async () => {
    const user = userEvent.setup();
    const previous = fixture();
    previous.plugins = [{ id: "demo@local", name: "Demo", scope: "local", description: null, enabled: true }];
    previous.pluginsSupported = true;
    previous.settings[`skill:${previous.skills[0].path}`] = {
      inheritedEnabled: true,
      overrideEnabled: null,
      pluginId: "demo@local",
    };
    listIntegrations.mockResolvedValue(previous);
    render(IntegrationsSection);
    await screen.findByText("code-reviewer");
    listIntegrations.mockResolvedValue({
      ...previous,
      skills: [],
      plugins: [{ ...previous.plugins[0], enabled: false }],
      errors: ["Plugins: package unavailable"],
    });
    await user.click(screen.getByRole("button", { name: "Refresh" }));
    await screen.findByText("Plugins: package unavailable");
    const row = screen.getByText("code-reviewer").closest(".card") as HTMLElement;
    expect(within(row).getByText("Disabled", { exact: true })).toBeInTheDocument();
  });

  it("offers an override but no destructive edits for inherited MCP servers", async () => {
    const user = userEvent.setup();
    const data = fixture();
    data.mcpServers[0].scope = "inherited";
    listIntegrations.mockResolvedValue(data);
    setIntegrationEnabled.mockResolvedValue(data);
    render(IntegrationsSection);
    const row = (await screen.findByText("GitHub")).closest(".card") as HTMLElement;
    expect(within(row).queryByRole("button", { name: "Edit" })).not.toBeInTheDocument();
    expect(within(row).queryByRole("button", { name: "Remove github" })).not.toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: "Disable" }));
    expect(setIntegrationEnabled).toHaveBeenCalledWith("mcp", "github", false, null);
  });

  it("keeps same-name skill copies separate when viewing and toggling", async () => {
    const user = userEvent.setup();
    const data = fixture();
    data.skills.push({ ...data.skills[0], path: "/project/.agents/skills/code-reviewer/SKILL.md", scope: "repo" });
    listIntegrations.mockResolvedValue(data);
    render(IntegrationsSection);
    const path = await screen.findByText("/project/.agents/skills/code-reviewer/SKILL.md");
    const row = path.closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Disable" }));
    expect(setSkillEnabled).toHaveBeenCalledWith(
      "code-reviewer",
      false,
      "/project/.agents/skills/code-reviewer/SKILL.md",
    );
  });

  it("uses marketplace identity for installed plugin controls", async () => {
    const user = userEvent.setup();
    const data = fixture();
    data.pluginsSupported = true;
    data.plugins = [
      { id: "demo@a", name: "Demo", scope: "a", description: "Format prose", enabled: true },
      { id: "demo@b", name: "Demo", scope: "b", description: null, enabled: false },
    ];
    listIntegrations.mockResolvedValue(data);
    setIntegrationEnabled.mockResolvedValue(data);
    render(IntegrationsSection, { projectPath: "/repo" });
    const control = await screen.findByRole("combobox", { name: "Setting for demo@b" });
    await user.selectOptions(control, "enabled");
    expect(setIntegrationEnabled).toHaveBeenLastCalledWith("plugin", "demo@b", true, "/repo");
  });
  it("renders MCP servers, skills, and the filter tabs", async () => {
    render(IntegrationsSection, {});
    // The live `serverInfo.title` wins over the config key when present.
    expect(await screen.findByText("GitHub")).toBeInTheDocument();
    expect(screen.getByText("linear")).toBeInTheDocument();
    expect(screen.getByText("code-reviewer")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "MCP" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Plugins" })).toBeInTheDocument();
  });

  it("filters to only MCP rows when the MCP tab is selected", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection, {});
    await screen.findByText("GitHub");
    await user.click(screen.getByRole("radio", { name: "MCP" }));
    expect(screen.queryByText("code-reviewer")).not.toBeInTheDocument();
    expect(screen.getByText("GitHub")).toBeInTheDocument();
  });

  it("toggles a server's enabled state", async () => {
    const user = userEvent.setup();
    const next = fixture();
    next.mcpServers[0].enabled = false;
    setMcpEnabled.mockResolvedValue(next);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("GitHub")).closest("[id^='mcp-row-']") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Disable" }));
    expect(setMcpEnabled).toHaveBeenCalledWith("github", false);
  });

  it("expands a server to show its tools and their parameters", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection, {});
    const row = (await screen.findByText("GitHub")).closest("[id^='mcp-row-']") as HTMLElement;
    // Collapsed: the count is offered, the tool itself is not shown yet.
    expect(within(row).queryByText("create_issue")).not.toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: /1 tool · 2 resources/ }));
    expect(within(row).getByText("create_issue")).toBeInTheDocument();
    expect(within(row).getByText("Open a new issue on a repository.")).toBeInTheDocument();
    // Required parameters are unmarked; optional ones get a `?`.
    expect(within(row).getByText(/^repo/)).toBeInTheDocument();
    expect(within(row).getByText(/^body\?/)).toBeInTheDocument();
  });

  it("shows server info, resources, and templates when expanded", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection, {});
    const row = (await screen.findByText("GitHub")).closest("[id^='mcp-row-']") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: /1 tool · 2 resources/ }));
    expect(within(row).getByText("Issues and code search.")).toBeInTheDocument();
    expect(within(row).getByText("github://repos/me/app/README.md")).toBeInTheDocument();
    expect(within(row).getByText("text/markdown")).toBeInTheDocument();
    expect(within(row).getByText("github://repos/{owner}/{repo}/issues/{n}")).toBeInTheDocument();
    await user.click(within(row).getByRole("button", { name: /example\.com/ }));
    expect(openExternalUrl).toHaveBeenCalledWith("https://example.com/github-mcp");
  });

  it("loads and renders SKILL.md on demand", async () => {
    const user = userEvent.setup();
    readSkill.mockResolvedValue("---\nname: code-reviewer\n---\n\n## Instructions\n\nRead the **whole** diff.");
    render(IntegrationsSection, {});
    const row = (await screen.findByText("code-reviewer")).closest(".card") as HTMLElement;
    expect(readSkill).not.toHaveBeenCalled();
    await user.click(within(row).getByRole("button", { name: /View SKILL.md/ }));
    expect(readSkill).toHaveBeenCalledWith("~/.codex/skills/code-reviewer/SKILL.md");
    expect(await within(row).findByText("Instructions")).toBeInTheDocument();
    expect(within(row).getByText("whole")).toBeInTheDocument();
  });

  it("reveals and opens a skill's files", async () => {
    const user = userEvent.setup();
    render(IntegrationsSection, {});
    const row = (await screen.findByText("code-reviewer")).closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Reveal code-reviewer in Finder" }));
    expect(revealInFinder).toHaveBeenCalledWith("~/.codex/skills/code-reviewer/SKILL.md");
    await user.click(within(row).getByRole("button", { name: "Open code-reviewer in Zed" }));
    expect(openInZed).toHaveBeenCalledWith("~/.codex/skills/code-reviewer/SKILL.md");
  });

  it("deletes user skills after confirmation, and never offers to delete system ones", async () => {
    const user = userEvent.setup();
    const next = fixture();
    next.skills = next.skills.filter((skill) => skill.name !== "code-reviewer");
    deleteSkill.mockResolvedValue(next);
    render(IntegrationsSection, {});
    const system = (await screen.findByText("Browser")).closest(".card") as HTMLElement;
    expect(within(system).queryByRole("button", { name: /Delete/ })).not.toBeInTheDocument();
    const row = screen.getByText("code-reviewer").closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Delete code-reviewer" }));
    expect(deleteSkill).not.toHaveBeenCalled();
    await user.click(within(row).getByRole("button", { name: "Confirm delete" }));
    expect(deleteSkill).toHaveBeenCalledWith("~/.codex/skills/code-reviewer/SKILL.md");
    await waitFor(() => expect(screen.queryByText("code-reviewer")).not.toBeInTheDocument());
  });

  it("creates a skill through the dialog and validates the name", async () => {
    const user = userEvent.setup();
    const next = fixture();
    next.skills.push({
      name: "release-notes",
      path: "~/.codex/skills/release-notes/SKILL.md",
      scope: "user",
      description: "Draft release notes.",
      enabled: true,
      displayName: null,
      shortDescription: null,
    });
    createSkill.mockResolvedValue(next);
    renderWithDialogs();
    await screen.findByText("code-reviewer");
    await user.click(screen.getByRole("button", { name: /Add skill/ }));
    await user.type(screen.getByLabelText("Name"), "Release Notes");
    await user.type(screen.getByLabelText("Description"), "Draft release notes.");
    await user.click(screen.getByRole("button", { name: "Create skill" }));
    expect(createSkill).not.toHaveBeenCalled();
    expect(screen.getByText(/Name must be lowercase/)).toBeInTheDocument();
    await user.clear(screen.getByLabelText("Name"));
    await user.type(screen.getByLabelText("Name"), "release-notes");
    await user.click(screen.getByRole("button", { name: "Create skill" }));
    expect(createSkill).toHaveBeenCalledWith({
      name: "release-notes",
      description: "Draft release notes.",
      body: null,
    });
    expect(await screen.findByText("release-notes")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Create skill" })).not.toBeInTheDocument());
  });

  it("offers a sign-in for a server that needs OAuth, and not for one that does not", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const linear = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;
    const github = screen.getByText("GitHub").closest("[id^='mcp-row-']") as HTMLElement;
    expect(within(github).queryByRole("button", { name: /Sign in/ })).not.toBeInTheDocument();

    await user.click(within(linear).getByRole("button", { name: /Sign in/ }));
    expect(mcpOauthLogin).toHaveBeenCalledWith("linear");
  });

  it("opens the link Codex returns and offers it again and to copy", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    expect(openExternalUrl).toHaveBeenCalledWith(LOGIN.authorizationUrl);
    expect(within(row).getByRole("button", { name: /Waiting for browser/ })).toBeDisabled();
    expect(within(row).getByText(LOGIN.authorizationUrl)).toBeInTheDocument();

    await user.click(within(row).getByRole("button", { name: /Open again/ }));
    expect(openExternalUrl).toHaveBeenCalledTimes(2);
    await user.click(within(row).getByRole("button", { name: /Copy link/ }));
    expect(copyText).toHaveBeenCalledWith(LOGIN.authorizationUrl);
    expect(within(row).getByRole("button", { name: /Copied/ })).toBeInTheDocument();
  });

  it("keeps the link on screen when the browser will not open", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    openExternalUrl.mockRejectedValueOnce(new Error("no browser"));
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    expect(within(row).getByRole("button", { name: /Copy link/ })).toBeInTheDocument();
  });

  it("cancels a sign-in and ignores its late completion", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    await user.click(within(row).getByRole("button", { name: "Cancel" }));
    expect(within(row).getByRole("button", { name: /Sign in/ })).toBeEnabled();
    expect(within(row).queryByText(LOGIN.authorizationUrl)).not.toBeInTheDocument();

    const reads = listMcpServerStatus.mock.calls.length;
    complete({ server: "linear", loginId: LOGIN.loginId, success: false, error: "timed out" });
    await waitFor(() => expect(listMcpServerStatus.mock.calls.length).toBeGreaterThan(reads));
    expect(within(row).queryByText(/Sign-in failed/)).not.toBeInTheDocument();
  });

  it("says why a sign-in failed", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    complete({ server: "linear", loginId: LOGIN.loginId, success: false, error: "access_denied" });
    expect(await within(row).findByText("Sign-in failed: access_denied")).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: /Sign in/ })).toBeEnabled();
  });

  it("keeps waiting when the completion is for an earlier attempt", async () => {
    const user = userEvent.setup();
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    const reads = listMcpServerStatus.mock.calls.length;
    complete({ server: "linear", loginId: "older", success: false, error: "superseded" });
    await waitFor(() => expect(listMcpServerStatus.mock.calls.length).toBeGreaterThan(reads));
    expect(within(row).getByRole("button", { name: /Waiting for browser/ })).toBeInTheDocument();
  });

  it("gives up waiting if Codex never reports back", async () => {
    mcpOauthLogin.mockResolvedValue(LOGIN);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("linear")).closest("[id^='mcp-row-']") as HTMLElement;
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      await fireEvent.click(within(row).getByRole("button", { name: /Sign in/ }));
      await vi.advanceTimersByTimeAsync(0);
      expect(within(row).getByRole("button", { name: /Waiting for browser/ })).toBeInTheDocument();

      await vi.advanceTimersByTimeAsync((MCP_OAUTH_TIMEOUT_SECS + 15) * 1000);
      expect(within(row).getByText("Sign-in timed out. Try again.")).toBeInTheDocument();
      expect(within(row).getByRole("button", { name: /Sign in/ })).toBeEnabled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("signs in a plugin server under its runtime name and clears the wait on completion", async () => {
    const user = userEvent.setup();
    const data = fixture();
    data.plugins = [{ id: "demo@local", name: "Demo", scope: "local", description: null, enabled: true }];
    data.pluginsSupported = true;
    data.mcpServers.push({
      ...data.mcpServers[1],
      name: "demo@local/honeycomb",
      transport: "plugin",
      url: null,
      bearerTokenEnvVar: null,
      enabled: true,
      scope: "plugin",
    });
    data.settings["mcp:demo@local/honeycomb"] = {
      inheritedEnabled: true,
      overrideEnabled: null,
      pluginId: "demo@local",
    };
    listIntegrations.mockResolvedValue(data);
    listMcpServerStatus.mockResolvedValue({
      ...statuses(),
      honeycomb: { name: "honeycomb", serverInfo: null, tools: {}, authStatus: "notLoggedIn", pluginId: "demo@local" },
    });
    mcpOauthLogin.mockResolvedValue({ authorizationUrl: "https://honeycomb.example/authorize" });
    render(IntegrationsSection, {});
    const row = (await screen.findByText("demo@local/honeycomb")).closest("[id^='mcp-row-']") as HTMLElement;

    await user.click(within(row).getByRole("button", { name: /Sign in/ }));
    expect(mcpOauthLogin).toHaveBeenCalledWith("honeycomb");
    expect(within(row).getByRole("button", { name: /Waiting for browser/ })).toBeInTheDocument();

    complete({ server: "honeycomb", loginId: null, success: true, error: null });
    await waitFor(() => expect(within(row).getByRole("button", { name: /Sign in/ })).toBeInTheDocument());
  });

  it("toggles a skill through Codex rather than assuming it took", async () => {
    const user = userEvent.setup();
    setSkillEnabled.mockResolvedValue(undefined);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("code-reviewer")).closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Disable" }));
    expect(setSkillEnabled).toHaveBeenCalledWith("code-reviewer", false, "~/.codex/skills/code-reviewer/SKILL.md");
    // Re-reads instead of mutating local state: once on mount, once after.
    await waitFor(() => expect(listIntegrations).toHaveBeenCalledTimes(2));
  });

  it("adds a new MCP server through the dialog", async () => {
    const user = userEvent.setup();
    saveMcpServer.mockResolvedValue(fixture());
    renderWithDialogs();
    await screen.findByText("GitHub");
    await user.click(screen.getByRole("button", { name: /Add MCP server/ }));
    await user.type(screen.getByLabelText("Name"), "notion");
    await user.type(screen.getByLabelText("Command"), "npx");
    await user.type(screen.getByLabelText("Arguments"), "-y server-notion");
    await user.click(screen.getByRole("button", { name: "Add server" }));
    await waitFor(() =>
      expect(saveMcpServer).toHaveBeenCalledWith({
        previousName: null,
        name: "notion",
        command: "npx",
        args: ["-y", "server-notion"],
        env: {},
        envKeys: [],
      }),
    );
  });

  it("prefills an existing stdio server and saves edits, including a rename", async () => {
    const user = userEvent.setup();
    saveMcpServer.mockResolvedValue(fixture());
    renderWithDialogs();
    const row = (await screen.findByText("GitHub")).closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Edit" }));

    // Args round-trip: editing must not silently drop them.
    expect(screen.getByLabelText<HTMLInputElement>("Arguments").value).toBe("-y @modelcontextprotocol/server-github");
    expect(screen.getByLabelText<HTMLInputElement>("Command").value).toBe("npx");

    const name = screen.getByLabelText("Name");
    await user.clear(name);
    await user.type(name, "gh");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(saveMcpServer).toHaveBeenCalledWith({
        previousName: "github",
        name: "gh",
        command: "npx",
        args: ["-y", "@modelcontextprotocol/server-github"],
        // No value typed, so the stored secret is preserved by omission while
        // the key stays in the desired set.
        env: {},
        envKeys: ["GITHUB_TOKEN"],
      }),
    );
  });

  it("edits an HTTP server's url and bearer token variable", async () => {
    const user = userEvent.setup();
    saveMcpServer.mockResolvedValue(fixture());
    renderWithDialogs();
    const row = (await screen.findByText("linear")).closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Edit" }));

    expect(screen.getByLabelText<HTMLInputElement>("URL").value).toBe("https://mcp.linear.app");
    const url = screen.getByLabelText("URL");
    await user.clear(url);
    await user.type(url, "https://mcp.linear.app/sse");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await waitFor(() =>
      expect(saveMcpServer).toHaveBeenCalledWith({
        previousName: "linear",
        name: "linear",
        url: "https://mcp.linear.app/sse",
        bearerTokenEnvVar: "LINEAR_API_KEY",
      }),
    );
  });

  it("keeps the server dialog open with the error when saving fails, and closes it on success", async () => {
    const user = userEvent.setup();
    saveMcpServer.mockRejectedValueOnce(new Error("config.toml is read-only")).mockResolvedValueOnce(fixture());
    renderWithDialogs();
    await screen.findByText("GitHub");
    await user.click(screen.getByRole("button", { name: /Add MCP server/ }));
    await user.click(screen.getByRole("button", { name: "Add server" }));
    expect(screen.getByText("Name is required.")).toBeInTheDocument();
    await user.type(screen.getByLabelText("Name"), "notion");
    await user.type(screen.getByLabelText("Command"), "npx");
    await user.click(screen.getByRole("button", { name: "Add server" }));
    expect(await screen.findByText("config.toml is read-only")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Add server" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Add server" })).not.toBeInTheDocument());
    expect(saveMcpServer).toHaveBeenCalledTimes(2);
  });

  it("removes a server only after confirmation", async () => {
    const user = userEvent.setup();
    const next = fixture();
    next.mcpServers = next.mcpServers.filter((server) => server.name !== "github");
    removeMcpServer.mockResolvedValue(next);
    render(IntegrationsSection, {});
    const row = (await screen.findByText("GitHub")).closest("[id^='mcp-row-']") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: "Remove github" }));
    await user.click(within(row).getByRole("button", { name: "Cancel" }));
    expect(removeMcpServer).not.toHaveBeenCalled();
    await user.click(within(row).getByRole("button", { name: "Remove github" }));
    await user.click(within(row).getByRole("button", { name: "Confirm remove" }));
    expect(removeMcpServer).toHaveBeenCalledWith("github");
    await waitFor(() => expect(screen.queryByText("GitHub")).not.toBeInTheDocument());
  });

  it("reports a SKILL.md that cannot be read and folds the row again", async () => {
    const user = userEvent.setup();
    readSkill.mockRejectedValue(new Error("Permission denied"));
    render(IntegrationsSection, {});
    const row = (await screen.findByText("code-reviewer")).closest(".card") as HTMLElement;
    await user.click(within(row).getByRole("button", { name: /View SKILL.md/ }));
    expect(await screen.findByText("Permission denied")).toBeInTheDocument();
    expect(within(row).queryByText("Loading SKILL.md…")).not.toBeInTheDocument();
  });
});
