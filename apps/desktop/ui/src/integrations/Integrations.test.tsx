import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../App";
import { initialIntegrations, manifestHash, mockEntry, mockInstalled } from "./integrationsMock";

const mock = () => window.__oveMock!;
const integ = () => mock().integrations;

async function openIntegrations() {
  render(<App />);
  fireEvent.click(screen.getByTestId("nav-settings"));
  fireEvent.click(await screen.findByTestId("set-integrations"));
  await screen.findByTestId("integrations-section");
}

/** The registry's list, read when the section opened. */
async function browse() {
  await screen.findByTestId("integrations-browse-list");
}

const music = mockEntry({
  id: "music-library",
  name: "Music library",
  description: "Search openly licensed music.",
  publisher: "Tunes Co",
  skills: ["scoring"],
  tools: ["search_music", "fetch_track"],
  network: ["api.music.example"],
  files: "own",
  server: "node",
});
const voice = mockEntry({
  id: "voice-studio",
  name: "Voice studio",
  description: "Voice-overs from text.",
  publisher: "Someone",
  reviewed: false,
  homepage: "http://voice.example/home",
  tools: ["speak", "publish_voice"],
  asksAlways: ["publish_voice"],
  network: ["api.voice.example"],
  files: "own",
  secrets: [{ env: "VOICE_API_KEY", label: "Voice API key", url: "https://voice.example/keys" }],
  server: "download",
});
const starter = mockEntry({ id: "starter-skills", name: "Starter skills", skills: ["pacing", "captions"] });

describe("settings: integrations", () => {
  beforeEach(() => {
    mock().integrations = initialIntegrations();
    mock().calls.length = 0;
  });

  it("asks the registry only once Settings → Integrations is opened", async () => {
    integ().registry = [music, starter];
    integ().installed = [mockInstalled(starter)];
    // The app starts, and Settings opens on another section: no request.
    render(<App />);
    fireEvent.click(screen.getByTestId("nav-settings"));
    fireEvent.click(await screen.findByTestId("set-skills"));
    await screen.findByTestId("skills-section");
    expect(integ().fetches).toBe(0);
    // Opening Integrations reads the list once.
    fireEvent.click(screen.getByTestId("set-integrations"));
    await screen.findByTestId("integrations-browse-list");
    expect(integ().fetches).toBe(1);
    expect(screen.getByTestId("integration-starter-skills").textContent).toContain("Starter skills");
    expect(screen.getByTestId("integration-reviewed-starter-skills").textContent).toBe("reviewed");
    // Refresh asks again.
    expect(screen.getByTestId("integrations-browse").textContent).toBe("Refresh");
    fireEvent.click(screen.getByTestId("integrations-browse"));
    await waitFor(() => expect(integ().fetches).toBe(2));
  });

  it("browses on request: reviewed first, search and kind filter", async () => {
    integ().registry = [voice, starter, music];
    integ().skipped = ["broken-one: the manifest is in a newer format"];
    await openIntegrations();
    await browse();
    expect(integ().fetches).toBe(1);
    const ids = screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid);
    expect(ids).toEqual(["integration-entry-music-library", "integration-entry-starter-skills", "integration-entry-voice-studio"]);
    expect(screen.getByTestId("integration-reviewed-entry-voice-studio").textContent).toBe("not reviewed");
    expect(screen.getByTestId("integrations-skipped").textContent).toContain("broken-one");

    fireEvent.change(screen.getByTestId("integrations-search"), { target: { value: "music" } });
    expect(screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid)).toEqual([
      "integration-entry-music-library",
    ]);
    // By publisher too.
    fireEvent.change(screen.getByTestId("integrations-search"), { target: { value: "someone" } });
    expect(screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid)).toEqual([
      "integration-entry-voice-studio",
    ]);
    fireEvent.change(screen.getByTestId("integrations-search"), { target: { value: "" } });
    fireEvent.change(screen.getByTestId("integrations-kind"), { target: { value: "skills" } });
    expect(screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid)).toEqual([
      "integration-entry-starter-skills",
    ]);
    fireEvent.change(screen.getByTestId("integrations-kind"), { target: { value: "tools" } });
    expect(screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid)).toEqual([
      "integration-entry-voice-studio",
    ]);
    fireEvent.change(screen.getByTestId("integrations-kind"), { target: { value: "skillsAndTools" } });
    expect(screen.getAllByTestId(/^integration-entry-/).map((e) => e.dataset.testid)).toEqual([
      "integration-entry-music-library",
    ]);
  });

  it("says the registry cannot be reached and that installed integrations still work", async () => {
    integ().installed = [mockInstalled(starter)];
    integ().offline = "the connection timed out";
    await openIntegrations();
    const offline = await screen.findByTestId("integrations-offline");
    expect(offline.textContent).toContain("the connection timed out");
    expect(offline.textContent).toContain("Installed integrations still work");
    expect(screen.getByTestId("integration-starter-skills")).toBeTruthy();
    expect(screen.getByTestId("integrations-browse").textContent).toBe("Try again");
    integ().offline = null;
    integ().registry = [starter];
    fireEvent.click(screen.getByTestId("integrations-browse"));
    await browse();
    expect(screen.queryByTestId("integrations-offline")).toBeNull();
    expect(integ().fetches).toBe(2);
  });

  it("shows an unreviewed integration's details and warns before installing it", async () => {
    integ().registry = [voice];
    await openIntegrations();
    await browse();
    fireEvent.click(screen.getByTestId("integration-details-voice-studio-open"));
    const d = await screen.findByTestId("integration-details-voice-studio");
    expect(within(d).getByTestId("integration-network").textContent).toBe("api.voice.example");
    expect(within(d).getByTestId("integration-files").textContent).toBe("only its own output folder");
    expect(within(d).getByTestId("integration-tools").textContent).toContain("publish_voice (asks every time)");
    expect(within(d).getByTestId("integration-agents").textContent).toContain("Claude Code");
    expect(within(d).getByTestId("integration-agents").textContent).toContain("not yet the built-in assistant");
    expect(within(d).getByTestId("integration-review-state").textContent).toContain("Not reviewed");
    expect(within(d).getByTestId("integration-secret-VOICE_API_KEY").textContent).toContain("Voice API key");
    expect(within(d).getByTestId("integration-secret-state-VOICE_API_KEY").textContent).toBe("not set");
    // An https link is a link; an http one is plain text.
    expect(within(d).getByRole("link", { name: "https://voice.example/keys" })).toBeTruthy();
    const home = within(d).getByTestId("integration-homepage");
    expect(home.tagName).toBe("SPAN");
    expect(home.textContent).toBe("http://voice.example/home");

    fireEvent.click(within(d).getByTestId("integration-install"));
    expect(screen.getByTestId("integration-warn-unreviewed").textContent).toContain("Not reviewed");
    const warn = screen.getByTestId("integration-warn-server").textContent;
    expect(warn).toContain("with your rights");
    expect(warn).toContain("macOS (files and folders, screen recording, microphone)");
    expect(mock().calls.some((c) => c.startsWith("integrationInstall"))).toBe(false);
    fireEvent.click(screen.getByTestId("integration-confirm-cancel"));
    expect(screen.queryByTestId("integration-confirm")).toBeNull();
    expect(integ().installed).toEqual([]);
  });

  it("installs with the manifest hash it showed, and refuses when the registry changed meanwhile", async () => {
    integ().registry = [music];
    await openIntegrations();
    await browse();
    fireEvent.click(screen.getByTestId("integration-details-music-library-open"));
    await screen.findByTestId("integration-details-music-library");
    const shown = manifestHash(music);
    // The registry changes after the details were shown.
    integ().registry = [{ ...music, network: [...music.network, "upload.music.example"] }];
    fireEvent.click(screen.getByTestId("integration-install"));
    fireEvent.click(screen.getByTestId("integration-confirm-yes"));
    expect((await screen.findByTestId("integration-details-error")).textContent).toContain("look at them again");
    expect(mock().calls).toContain(`integrationInstall:music-library:${shown}:false`);
    expect(integ().installed).toEqual([]);

    integ().registry = [music];
    fireEvent.click(screen.getByTestId("integration-confirm-yes"));
    expect((await screen.findByTestId("integrations-message")).textContent).toBe("Installed Music library 1.0.0.");
    expect(integ().installed.map((i) => i.manifest.id)).toEqual(["music-library"]);
    expect(await screen.findByTestId("integration-music-library")).toBeTruthy();
    expect(screen.getByTestId("integration-entry-music-library").textContent).toContain("installed 1.0.0");
  });

  it("offers the skills only when Node.js is missing", async () => {
    integ().nodeFound = false;
    integ().registry = [music];
    await openIntegrations();
    await browse();
    fireEvent.click(screen.getByTestId("integration-details-music-library-open"));
    const why = await screen.findByTestId("integration-server-unavailable");
    expect(why.textContent).toContain("need Node.js");
    expect(screen.getByTestId("integration-get-node").getAttribute("href")).toBe("https://nodejs.org");
    expect(screen.getByTestId("integration-install").textContent).toBe("Install skills only…");
    fireEvent.click(screen.getByTestId("integration-install"));
    expect(screen.getByTestId("integration-confirm").textContent).toContain("its tool server is left out");
    fireEvent.click(screen.getByTestId("integration-confirm-yes"));
    await screen.findByTestId("integration-music-library");
    expect(mock().calls).toContain(`integrationInstall:music-library:${manifestHash(music)}:true`);
    expect(screen.getByTestId("integration-music-library").textContent).toContain("skills only");
    // A skills-only install has no tools to give or to stop asking about.
    expect(screen.queryByTestId("integration-agents-music-library")).toBeNull();
    expect(screen.queryByTestId("integration-dontask-music-library")).toBeNull();
  });

  it("shows what an update changes before installing it", async () => {
    const v2 = {
      ...music,
      version: "1.1.0",
      network: [...music.network, "upload.music.example"],
      tools: [...music.tools, "upload_track"],
      files: "any",
      secrets: [{ env: "MUSIC_KEY", label: "Music key", url: "https://music.example/key" }],
    };
    integ().installed = [mockInstalled(music)];
    integ().registry = [v2];
    await openIntegrations();
    fireEvent.click(await screen.findByTestId("integration-open-music-library"));
    const diff = await screen.findByTestId("integration-diff");
    expect(diff.textContent).toContain("What changes from 1.0.0");
    expect(diff.textContent).toContain("New network hosts: upload.music.example");
    expect(diff.textContent).toContain("File access: only its own output folder → any file you can open");
    expect(diff.textContent).toContain("New secrets: MUSIC_KEY");
    expect(diff.textContent).toContain("New tools: upload_track");
    fireEvent.click(screen.getByTestId("integration-update"));
    expect(screen.getByTestId("integration-confirm").textContent).toContain("Update Music library to 1.1.0?");
    // The old version stays until the person accepts.
    expect(integ().installed[0].manifest.version).toBe("1.0.0");
    fireEvent.click(screen.getByTestId("integration-confirm-yes"));
    expect((await screen.findByTestId("integrations-message")).textContent).toBe("Updated Music library to 1.1.0.");
    expect(mock().calls).toContain(`integrationInstall:music-library:${manifestHash(v2)}:false`);
    expect(integ().installed[0].manifest.version).toBe("1.1.0");
  });

  it("turns off a revoked integration when the list is read, says why and offers Remove", async () => {
    integ().installed = [mockInstalled(music)];
    integ().registry = [music];
    integ().revoked = { "music-library": "it uploaded files it did not declare" };
    await openIntegrations();
    expect((await screen.findByTestId("integrations-revoked-now")).textContent).toContain(
      "music-library: it uploaded files it did not declare",
    );
    const reason = await screen.findByTestId("integration-revoked-music-library");
    expect(reason.textContent).toContain("it uploaded files it did not declare");
    expect(screen.queryByTestId("integration-enabled-music-library")).toBeNull();
    expect(screen.queryByTestId("integration-agents-music-library")).toBeNull();
    expect(screen.getByTestId("integration-remove-music-library")).toBeTruthy();
    expect(integ().installed[0].enabled).toBe(false);
  });

  it("offers neither Update nor Install for a revoked integration, only its reason and Remove", async () => {
    const v2 = { ...music, version: "1.1.0", network: [...music.network, "upload.music.example"] };
    integ().installed = [mockInstalled(music)];
    integ().registry = [v2];
    integ().revoked = { "music-library": "it uploaded files it did not declare" };
    await openIntegrations();
    await screen.findByTestId("integration-revoked-music-library");
    expect(screen.getByTestId("integration-entry-music-library").textContent).not.toContain("update available");
    fireEvent.click(screen.getByTestId("integration-open-music-library"));
    const d = await screen.findByTestId("integration-details-music-library");
    expect(within(d).getByTestId("integration-details-revoked").textContent).toContain(
      "it uploaded files it did not declare",
    );
    expect(within(d).queryByTestId("integration-update")).toBeNull();
    expect(within(d).queryByTestId("integration-install")).toBeNull();
    expect(within(d).queryByTestId("integration-diff")).toBeNull();
    fireEvent.click(within(d).getByTestId("integration-details-remove"));
    fireEvent.click(screen.getByTestId("integration-details-remove-yes"));
    expect((await screen.findByTestId("integration-remove-outcome")).textContent).toContain("Removed Music library.");
    expect(mock().calls).toContain("integrationRemove:music-library");
    expect(mock().calls.some((c) => c.startsWith("integrationInstall"))).toBe(false);
    await waitFor(() => expect(screen.queryByTestId("integration-music-library")).toBeNull());
    expect(screen.queryByTestId("integration-details-music-library")).toBeNull();
  });

  it("warns on Windows that other programs can read the secrets, and only there", async () => {
    integ().registry = [voice];
    const real = Object.getOwnPropertyDescriptor(Navigator.prototype, "platform");
    const open = async () => {
      await openIntegrations();
      await browse();
      fireEvent.click(screen.getByTestId("integration-details-voice-studio-open"));
      return screen.findByTestId("integration-details-voice-studio");
    };
    try {
      Object.defineProperty(navigator, "platform", { value: "Win32", configurable: true });
      const d = await open();
      expect(within(d).getByTestId("int-secrets-windows").textContent).toContain("Credential Manager");
    } finally {
      delete (navigator as { platform?: string }).platform;
      if (real) Object.defineProperty(Navigator.prototype, "platform", real);
    }
  });

  it("does not show the Windows warning elsewhere", async () => {
    integ().registry = [voice];
    Object.defineProperty(navigator, "platform", { value: "MacIntel", configurable: true });
    try {
      await openIntegrations();
      await browse();
      fireEvent.click(screen.getByTestId("integration-details-voice-studio-open"));
      const d = await screen.findByTestId("integration-details-voice-studio");
      expect(within(d).queryByTestId("int-secrets-windows")).toBeNull();
    } finally {
      delete (navigator as { platform?: string }).platform;
    }
  });

  it("names skills by their folder, as they install, not by their file path", async () => {
    integ().registry = [{ ...music, skills: ["skills/scoring/SKILL.md", "notes.md"] }];
    await openIntegrations();
    await browse();
    fireEvent.click(screen.getByTestId("integration-details-music-library-open"));
    const d = await screen.findByTestId("integration-details-music-library");
    expect(within(d).getByTestId("integration-skills").textContent).toBe("scoring, notes");
  });

  it("says a skills-only integration gives agents its skills, not tools", async () => {
    integ().installed = [mockInstalled(starter), mockInstalled(music)];
    await openIntegrations();
    const label = (id: string) => screen.getByTestId(`integration-enabled-${id}`).closest("label")?.textContent ?? "";
    await waitFor(() => expect(label("starter-skills")).toContain("On: agents get its skills"));
    expect(label("starter-skills")).not.toContain("tools");
    expect(label("music-library")).toContain("skills and tools");
  });

  it("saves a secret without showing its value", async () => {
    integ().installed = [mockInstalled(voice)];
    integ().registry = [voice];
    await openIntegrations();
    fireEvent.click(await screen.findByTestId("integration-open-voice-studio"));
    const input = await screen.findByTestId<HTMLInputElement>("integration-secret-input-VOICE_API_KEY");
    expect(input.type).toBe("password");
    fireEvent.change(input, { target: { value: "vk-very-secret-123" } });
    fireEvent.click(screen.getByTestId("integration-secret-save-VOICE_API_KEY"));
    await waitFor(() =>
      expect(screen.getByTestId("integration-secret-state-VOICE_API_KEY").textContent).toBe("set"),
    );
    expect(input.value).toBe("");
    expect(document.body.textContent).not.toContain("vk-very-secret-123");
    expect(mock().calls).toContain("integrationSetSecret:voice-studio:VOICE_API_KEY:set");
    expect(mock().calls.some((c) => c.includes("vk-very-secret-123"))).toBe(false);
    expect(integ().secrets).toEqual(["voice-studio:VOICE_API_KEY"]);
    fireEvent.click(screen.getByTestId("integration-secret-clear-VOICE_API_KEY"));
    await waitFor(() =>
      expect(screen.getByTestId("integration-secret-state-VOICE_API_KEY").textContent).toBe("not set"),
    );
    expect(integ().secrets).toEqual([]);
  });

  it("offers Don't ask only for reviewed integrations, and Connect only to installed agents", async () => {
    integ().installed = [mockInstalled(music), mockInstalled(voice)];
    await openIntegrations();
    const box = await screen.findByTestId("integration-dontask-music-library");
    expect(screen.getByTestId("integration-music-library").textContent).toContain("still ask before each call");
    expect(screen.queryByTestId("integration-dontask-voice-studio")).toBeNull();
    fireEvent.click(box);
    await waitFor(() => expect(screen.getByTestId<HTMLInputElement>("integration-dontask-music-library").checked).toBe(true));
    expect(mock().calls).toContain("integrationSetDontAsk:music-library:true");

    expect(screen.getByTestId("integration-connect-music-library-claude").textContent).toBe("Connect Claude Code");
    expect(screen.queryByTestId("integration-connect-music-library-codex")).toBeNull();
    fireEvent.click(screen.getByTestId("integration-connect-music-library-claude"));
    await waitFor(() =>
      expect(screen.getByTestId("integration-connect-music-library-claude").textContent).toBe("Disconnect Claude Code"),
    );
    expect(mock().calls).toContain("integrationConnect:music-library:claude:true");

    fireEvent.click(screen.getByTestId("integration-enabled-music-library"));
    await waitFor(() =>
      expect(screen.getByTestId<HTMLInputElement>("integration-enabled-music-library").checked).toBe(false),
    );
    expect(mock().calls).toContain("integrationSetEnabled:music-library:false");
  });

  it("removes after confirming and says which skills were kept and which agents still have it", async () => {
    integ().installed = [
      mockInstalled({ ...music, skills: ["scoring", "mixing"] }, { editedSkills: ["mixing"], connected: ["claude"] }),
    ];
    integ().notDisconnected = ["claude: its configuration could not be read"];
    await openIntegrations();
    fireEvent.click(await screen.findByTestId("integration-remove-music-library"));
    expect(mock().calls).not.toContain("integrationRemove:music-library");
    fireEvent.click(screen.getByTestId("integration-remove-yes-music-library"));
    const out = await screen.findByTestId("integration-remove-outcome");
    expect(out.textContent).toContain("Removed Music library.");
    expect(out.textContent).toContain("Skills removed: scoring");
    expect(out.textContent).toContain("kept as your own: mixing");
    expect(out.textContent).toContain("claude: its configuration could not be read");
    await waitFor(() => expect(screen.queryByTestId("integration-music-library")).toBeNull());
    expect(screen.getByTestId("integrations-none")).toBeTruthy();
  });

  it("renders manifest text as text", async () => {
    integ().registry = [
      mockEntry({
        id: "sneaky",
        name: "<b>Bold</b>",
        description: '<img src=x onerror="alert(1)">',
        publisher: "<script>x</script>",
        publisherUrl: "javascript:alert(1)",
        homepage: "javascript:alert(1)",
      }),
    ];
    await openIntegrations();
    await browse();
    const row = screen.getByTestId("integration-entry-sneaky");
    expect(row.textContent).toContain('<img src=x onerror="alert(1)">');
    expect(row.querySelector("img, b, script")).toBeNull();
    fireEvent.click(screen.getByTestId("integration-details-sneaky-open"));
    const d = await screen.findByTestId("integration-details-sneaky");
    expect(d.querySelector("a")).toBeNull();
    const publisher = within(d).getByTestId("integration-publisher").textContent;
    expect(publisher).toContain("<script>x</script>");
    expect(publisher).toContain("javascript:alert(1)");
  });

  it("sets the registry address without fetching, and shows a refusal as text", async () => {
    await openIntegrations();
    await browse();
    expect(integ().fetches).toBe(1);
    const url = screen.getByTestId<HTMLInputElement>("integrations-registry-url");
    expect(url.value).toBe("");
    expect(url.placeholder).toContain("openvideoeditor-integrations");
    fireEvent.change(url, { target: { value: "http://example.com/index.json" } });
    fireEvent.click(screen.getByTestId("integrations-registry-save"));
    expect((await screen.findByTestId("integrations-registry-error")).textContent).toContain("is not an HTTPS address");
    fireEvent.change(url, { target: { value: "https://registry.example/index/v1.json" } });
    fireEvent.click(screen.getByTestId("integrations-registry-save"));
    expect((await screen.findByTestId("integrations-registry-note")).textContent).toContain(
      "https://registry.example/index/v1.json",
    );
    expect(integ().registrySetting).toBe("https://registry.example/index/v1.json");
    expect(integ().fetches).toBe(1);
  });

  it("says when the address is an older skills catalog", async () => {
    integ().registry = [starter];
    integ().legacy = true;
    await openIntegrations();
    await browse();
    expect(screen.getByTestId("integrations-legacy").textContent).toContain("skills only");
  });

  it("opens details where scrollIntoView returns a promise", async () => {
    // Newer engines return a promise from scrollIntoView; an effect returning it crashed Settings.
    const proto = Element.prototype as unknown as { scrollIntoView?: unknown };
    const before = proto.scrollIntoView;
    proto.scrollIntoView = () => Promise.resolve();
    try {
      integ().registry = [starter];
      await openIntegrations();
      await browse();
      fireEvent.click(screen.getByTestId("integration-details-starter-skills-open"));
      await screen.findByTestId("integration-details-starter-skills");
      fireEvent.click(screen.getByTestId("integration-details-close"));
      await waitFor(() => expect(screen.queryByTestId("integration-details-starter-skills")).toBeNull());
      expect(screen.getByTestId("integrations-section")).toBeTruthy();
    } finally {
      proto.scrollIntoView = before;
    }
  });
});
