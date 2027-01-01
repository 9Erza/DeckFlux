<script>
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
  import Deck from "./Deck.svelte";
  import DiscordWizard from "./DiscordWizard.svelte";
  import AiSetup from "./AiSetup.svelte";
  import Icon from "./Icon.svelte";
  import Inspector from "./Inspector.svelte";
  import { actionTitle, newAction, onLook, SIDE_ACTIONS } from "./actions.js";
  import { open, save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { addProfiles, effects, updateFolderRefs } from "./profiles.js";
  import { createHistory } from "./history.js";
  import { PAGES, pageControls } from "./pages.js";
  import { STARTERS, applyStarters, supportKey } from "./starters.js";
  import { LANGUAGES, errorText, setLanguage, t } from "./i18n.svelte.js";
  import { readIcon, renderImage, shrinkIcon } from "./render.js";

  // Shown while no deck is connected, so profiles can still be edited.
  const OFFLINE = { keys: 10, key_columns: 5, knobs: 4, strip: true, holds: true, side: 0 };

  let config = $state.raw(null);
  let deck = $state.raw(null);
  let decks = $state.raw([]);
  let loadError = $state("");
  let secretRefused = $state(false);
  let error = $state("");
  let folder = $state("root");
  let selected = $state("key:0");
  let systemLanguage = "en";
  let clipboard = $state.raw(null);
  let autostart = $state(false);
  let confirming = $state("");
  let menu = $state.raw(null);
  let programs = $state.raw([]);
  // Profiles read from a file, waiting for the user's yes.
  let incoming = $state.raw(null);
  let firstRun = $state(false);
  let settings = $state(false);
  let starters = $state([]);
  let version = $state("");
  let deckError = $state("");
  // Undefined before asking, then the newer version or "".
  let newer = $state();

  let layout = $derived(deck ?? OFFLINE);
  // The pictures the deck shows right now, for the folder that is open here.
  let shown = $derived.by(() => {
    const prefix = `${config?.active_profile}/${folder}/`;
    return Object.fromEntries(
      Object.entries(values)
        .filter(([button]) => button.startsWith(prefix))
        .map(([button, picture]) => [button.slice(prefix.length), picture]),
    );
  });
  const deckName = (d) => config.deck_names?.[d.id] || (d.id === "screen" ? t("deck.screen") : d.name);
  let profile = $derived(config?.profiles[config.active_profile]);
  let controls = $derived(profile?.folders[folder] ?? {});
  let pages = $derived(profile?.pages ?? []);
  let folders = $derived(
    Object.keys(profile?.folders ?? {}).filter((f) => f !== "root" && !pages.includes(f)),
  );
  let navTargets = $derived(
    Object.keys(profile?.folders ?? {}).filter((f) => f !== "root"),
  );

  // One size for every deck; each driver scales it to its own screens.
  function screenSize(control) {
    if (control.startsWith("key:") || control.startsWith("side:")) return [120, 120];
    if (control.startsWith("strip-tap:")) return [176, 112];
    return null;
  }

  /** Fills in the images the deck shows: the normal one and the "on" one. */
  async function draw(b, size) {
    b.image = await renderImage(b, size);
    const look = onLook(b.action);
    // What the user chose wins over the defaults; a chosen icon stays.
    b.on_image = look && (await renderImage({ ...b, ...look, icon: b.icon ?? look.icon, ...b.on }, size));
    if (!b.on_image) delete b.on_image;
  }

  // What is being touched on the shown deck, and what its live tiles read.
  let pressed = $state.raw([]);
  let values = $state.raw({});
  $effect(() => {
    const unlisten = listen("input", ({ payload: [id, control, down] }) => {
      if (id !== deck?.id) return;
      if (down) pressed = [...pressed.filter((c) => c !== control), control];
      // Long enough to be seen after a quick tap or a turn of a knob.
      else setTimeout(() => (pressed = pressed.filter((c) => c !== control)), 180);
    });
    const timer = setInterval(async () => {
      if (!document.hidden && deck) values = await invoke("live");
    }, 500);
    const drawn = listen("live", async ({ payload: id }) => {
      if (!document.hidden && id === deck?.id) values = await invoke("live");
    });
    return () => {
      clearInterval(timer);
      drawn.then((stop) => stop());
      unlisten.then((stop) => stop());
    };
  });

  async function refresh() {
    const state = await invoke("get_state");
    config = state.config;
    systemLanguage = state.system_language;
    setLanguage(config.language, systemLanguage);
    deck = state.deck;
    decks = state.decks ?? [];
    loadError = state.load_error ?? "";
    secretRefused = state.secret_refused ?? false;
    deckError = state.deck_error ?? "";
    firstRun = state.first_run;
    version = state.version;
    if (!config.profiles[config.active_profile]?.folders[folder]) folder = "root";
  }

  /** Redraws screens saved by an older version of the renderer. */
  async function redrawAll() {
    const next = structuredClone(config);
    let changed = false;
    for (const p of Object.values(next.profiles))
      for (const bindings of Object.values(p.folders))
        for (const [control, b] of Object.entries(bindings)) {
          const size = screenSize(control);
          if (!size) continue;
          const before = [b.image ?? undefined, b.on_image ?? undefined];
          await draw(b, size).catch(() => {});
          changed ||= before[0] !== b.image || before[1] !== b.on_image;
        }
    // Not something the user did, so not something to undo.
    if (changed) await save(next, false);
  }

  $effect(() => {
    const first = refresh();
    // The window is hidden until the first page is in it.
    first.finally(() => tick().then(() => invoke("ready")).then(() => checkBridge("status")));
    first
      // On a first start this waits for the welcome screen: saving ends it.
      .then(() => loadError || firstRun || redrawAll())
      .catch((e) => (error = String(e)));
    isEnabled().then((on) => (autostart = on));
    const unlisten = listen("changed", refresh);
    const failures = listen(
      "action-failed",
      (e) => (error = t("error.action", { detail: errorText(e.payload) })),
    );
    return () => {
      unlisten.then((stop) => stop());
      failures.then((stop) => stop());
    };
  });

  const history = createHistory();
  let undoable = $state(0);
  let redoable = $state(0);

  async function travel(step) {
    const other = step.call(history, config);
    if (!other) {
      undoable = history.size;
      redoable = history.redoSize;
      return;
    }
    const prevFolder = folder;
    if (!other.profiles[other.active_profile].folders[folder]) folder = "root";
    if (!(await save(other, false))) {
      const reverse = step === history.undo ? history.redo : history.undo;
      reverse.call(history, other);
      folder = prevFolder;
    }
    undoable = history.size;
    redoable = history.redoSize;
  }
  const undo = () => travel(history.undo);
  const redo = () => travel(history.redo);

  async function save(next, record = true) {
    try {
      secretRefused = await invoke("save_config", { config: next });
      if (record) {
        history.record(config, next);
        undoable = history.size;
        redoable = history.redoSize;
      }
      config = next;
      setLanguage(next.language, systemLanguage);
      error = "";
      return true;
    } catch (e) {
      error = String(e);
      return false;
    }
  }

  /** Applies `change` to a copy of the configuration and saves it. */
  function edit(change) {
    const next = structuredClone(config);
    change(next, next.profiles[next.active_profile]);
    return save(next);
  }

  /** Stores a binding, redrawing its screen; an empty one is removed. */
  async function put(control, binding, name = folder) {
    if (!control) return false;
    const next = { ...binding };
    const size = screenSize(control);
    delete next.image;
    delete next.on_image;
    if (size) await draw(next, size);
    return edit((_, p) => {
      const used = ["label", "icon", "color", "style", "action", "long_action", "double_action"].some((k) => next[k]);
      if (used) p.folders[name][control] = next;
      else delete p.folders[name][control];
    });
  }

  /**
   * A knob's other two controls that set the volume of the same program as this one did, moved to
   * its new program and step, so that left, right and press are changed at once.
   */
  function sameKnob(control, action) {
    const [kind, knob] = control.split(":");
    const previous = controls[control]?.action;
    const old = previous?.id === "app_volume" ? previous.params?.program : undefined;
    if (!kind.startsWith("knob-") || action?.id !== "app_volume" || old === undefined) return [];
    return ["knob-left", "knob-right", "knob-press"]
      .map((k) => `${k}:${knob}`)
      .filter((other) => {
        const a = controls[other]?.action;
        return other !== control && a?.id === "app_volume" && a.params.program === old;
      })
      .map((other) => {
        const { program, step } = action.params;
        const params = { ...controls[other].action.params, program, step };
        return [other, { ...controls[other], action: { ...controls[other].action, params } }];
      });
  }

  function update(patch) {
    const [control, name] = [selected, folder];
    const others = sameKnob(control, patch.action);
    return (async () => {
      if (!(await put(control, { ...controls[control], ...patch }))) return;
      for (const [other, binding] of others) {
        if (!(await put(other, binding, name))) return;
      }
      if (patch.action?.id === "open") await siteIcon(control, name, patch.action.params.target);
    })().catch((e) => (error = e.message));
  }

  // Icons fetched since the window opened, which a new address may replace.
  const fetched = new Set();

  /** Gives a key that opens a web page that site's icon, unless it has a picture of its own. */
  async function siteIcon(control, name, url) {
    if (!screenSize(control) || !/^https?:\/\/[^/]+\.[^/]/i.test(url ?? "")) return;
    const data = await invoke("favicon", { url });
    const binding = config.profiles[config.active_profile].folders[name]?.[control];
    const own = binding?.icon && !binding.icon.startsWith("lucide:") && !fetched.has(binding.icon);
    if (!data || binding?.action?.params?.target !== url || own) return;
    const icon = await shrinkIcon(data);
    fetched.add(icon);
    await put(control, { ...binding, icon }, name);
  }

  // A knob that turns a volume shows it on the screen above; the user says when.
  const KNOB_CONTROLS = ["knob-left", "knob-right", "knob-press"];
  const turnsVolume = (a) =>
    a?.id === "app_volume" || (a?.id === "media" && ["volume_up", "volume_down", "mute"].includes(a.params?.command));
  // The strip zone above a knob is where its bar shows, so the choice is offered there too.
  let knobOf = $derived(
    [...KNOB_CONTROLS, "strip-tap"].includes(selected.split(":")[0]) ? selected.split(":")[1] : null,
  );
  let knobBindings = $derived(knobOf === null ? [] : KNOB_CONTROLS.map((k) => `${k}:${knobOf}`));
  let knobBar = $derived(
    knobBindings.some((c) => turnsVolume(controls[c]?.action))
      ? (knobBindings.map((c) => controls[c]?.style?.level).find(Boolean) ?? "")
      : null,
  );
  function setKnobBar(level) {
    const targets = knobBindings.filter((c) => controls[c]?.action);
    edit((_, p) => {
      for (const c of targets) {
        const binding = p.folders[folder][c];
        const style = { ...binding.style, level: level || undefined };
        if (!level) delete style.level;
        binding.style = Object.keys(style).length ? style : undefined;
      }
    });
  }

  /** Puts the dragged page tab where another one is. */
  function dropPage(event, target) {
    const moved = event.dataTransfer.getData("application/x-deckflux-page");
    if (!moved || moved === target) return;
    event.preventDefault();
    edit((_, p) => {
      const to = p.pages.indexOf(target);
      p.pages.splice(p.pages.indexOf(moved), 1);
      p.pages.splice(to, 0, moved);
    });
  }

  /** An action dragged from the list; the control keeps its own look. */
  function assign(control, { action, icon, title }) {
    // A side screen can only show something.
    if (control.startsWith("side:") && !SIDE_ACTIONS.includes(action.id)) return;
    const current = controls[control] ?? {};
    const label = current.label || (screenSize(control) && title) || undefined;
    selected = control;
    return put(control, { ...current, action, icon: current.icon ?? icon, label }).catch((e) => (error = e.message));
  }

  /** Swaps two controls, so nothing is lost by dropping onto a used one. */
  async function move(from, to) {
    if (from === to || !controls[from]) return;
    const [source, target, name] = [controls[from], controls[to], folder];
    selected = to;
    if (!(await put(to, source, name))) return;
    await put(from, target ?? {}, name);
  }

  /** Copies the selected screen's look, not its icon or text, to the other used keys. */
  async function styleAll() {
    const { color, style } = controls[selected] ?? {};
    const name = folder;
    for (const control of Object.keys(controls)) {
      if (!control.startsWith("key:") || control === selected) continue;
      const current = config.profiles[config.active_profile].folders[name][control];
      if (!(await put(control, { ...current, color, style }, name))) break;
    }
  }

  async function renameFolder(event) {
    const [from, to] = [folder, event.target.value.trim()];
    event.target.value = from;
    if (!to || to === from || to === "root" || profile.folders[to]) return;
    const ok = await edit((_, p) => {
      p.folders[to] = p.folders[from];
      delete p.folders[from];
      if (p.pages) p.pages = p.pages.map((n) => (n === from ? to : n));
      updateFolderRefs(p, from, to);
    });
    if (ok) openFolder(to);
  }

  async function pickFile(event, apply) {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file) return;
    try {
      await apply(await readIcon(file));
    } catch (e) {
      error = e.message;
    }
  }

  function copy() {
    if (selected) clipboard = controls[selected] ?? null;
  }

  function paste() {
    if (clipboard) put(selected, clipboard);
  }

  /** Right click on a control: our own menu instead of the webview's. */
  function openMenu(control, event) {
    selected = control;
    // Opened from the keyboard there is no pointer position, so use the control.
    const box = event.currentTarget.getBoundingClientRect();
    const x = event.clientX || box.left;
    const y = event.clientY || box.bottom;
    menu = { x: Math.min(x, innerWidth - 180), y: Math.min(y, innerHeight - 130) };
  }

  function pickFromMenu(action) {
    menu = null;
    action();
  }

  // Only text fields keep the webview menu, for cut and paste.
  function noBrowserMenu(event) {
    if (!event.target.closest("input, textarea")) event.preventDefault();
  }

  function keydown(event) {
    const modalOpen = Boolean(settings || incoming || tour || (firstRun && !loadError));
    if (event.key === "Escape") {
      // Editing a field ends first, then a dialog closes.
      if (event.target.closest?.("input, textarea, select")) return void event.target.blur();
      if (incoming) return void (incoming = null);
      if (settings) return void (settings = false);
      if (tour && tour !== "pick") return void (tour = "");
      if (menu) return void (menu = null);
      if (!modalOpen) selected = "";
      return;
    }
    if (modalOpen || event.target.closest("input, textarea, select")) return;
    const command = event.ctrlKey || event.metaKey;
    const key = event.key.toLowerCase();
    if (command && key === "c") copy();
    else if (command && key === "v") paste();
    else if (command && key === "z") event.shiftKey ? redo() : undo();
    else if (command && key === "y") redo();
    else if (event.key === "Delete") put(selected, {});
  }

  async function newFolder() {
    let i = 1;
    while (profile.folders[t("app.folderNumber", { n: i })]) i++;
    const name = t("app.folderNumber", { n: i });
    const [control, from] = [selected, folder];
    if (!(await edit((_, p) => (p.folders[name] = {})))) return;
    await put("key:0", { label: t("action.back"), action: newAction("back") }, name);
    const action = { ...newAction("open_folder"), params: { folder: name } };
    await put(control, { ...config.profiles[config.active_profile].folders[from][control], action }, from);
  }

  /** A page or folder picked here goes onto the deck too, to be seen and used. */
  function openFolder(name) {
    folder = name;
    invoke("show_folder", { folder: name }).catch((e) => (error = String(e)));
  }

  /** Adds a page of ready-made keys and opens it. */
  async function addTemplate(event) {
    const id = event.target.value;
    event.target.value = "";
    if (!id) return;
    let name = t(`page.${id}`);
    for (let i = 2; profile.folders[name]; i++) name = `${t(`page.${id}`)} ${i}`;
    const mac = navigator.userAgent.includes("Mac");
    const made = pageControls(id, layout.keys, t, mac);
    const opener = await pageOpener(name);
    for (const [control, binding] of Object.entries(made)) await draw(binding, screenSize(control));
    const ok = await edit((_, p) => {
      p.folders[name] = made;
      p.pages = [...(p.pages ?? []), name];
      addOpener(p, opener);
    });
    if (ok) openFolder(name);
  }

  /** The key that leads to a page, for a deck without swipes. */
  async function pageOpener(name) {
    const opener = { label: name, icon: "lucide:layers", action: { ...newAction("open_folder"), params: { folder: name } } };
    await draw(opener, screenSize("key:0"));
    return opener;
  }

  /** Puts it on the first free key of the first page; a full page stays as it is. */
  function addOpener(p, opener) {
    const root = p.folders.root;
    const free = Array.from({ length: layout.keys }, (_, i) => `key:${i}`).find((k) => !root[k]);
    if (free) root[free] = opener;
  }

  async function newPage() {
    let i = 2;
    while (profile.folders[t("app.pageNumber", { n: i })]) i++;
    const name = t("app.pageNumber", { n: i });
    const opener = await pageOpener(name);
    edit((_, p) => {
      p.folders[name] = {};
      p.pages = [...(p.pages ?? []), name];
      addOpener(p, opener);
    }).then((ok) => ok && openFolder(name));
  }

  /** Moves the open page one place earlier or later; the first page stays first. */
  function movePage(step) {
    const from = pages.indexOf(folder);
    edit((_, p) => p.pages.splice(from + step, 0, ...p.pages.splice(from, 1)));
  }

  /** A copy of the open page, right after it. */
  async function copyPage() {
    const source = folder;
    let i = 2;
    while (profile.folders[`${source} (${i})`]) i++;
    const name = `${source} (${i})`;
    const opener = await pageOpener(name);
    edit((_, p) => {
      p.folders[name] = structuredClone(p.folders[source]);
      p.pages.splice(p.pages.indexOf(source) + 1, 0, name);
      addOpener(p, opener);
    }).then((ok) => ok && openFolder(name));
  }

  /** The first click arms the button, the second one deletes. */
  function confirmed(what) {
    if (confirming !== what) {
      confirming = what;
      return false;
    }
    confirming = "";
    return true;
  }

  async function deleteFolder() {
    if (!confirmed("folder")) return;
    const name = folder;
    const ok = await edit((_, p) => {
      delete p.folders[name];
      if (p.pages) p.pages = p.pages.filter((n) => n !== name);
      updateFolderRefs(p, name, null);
    });
    if (ok) openFolder("root");
  }

  async function addProfile(copyOf) {
    const id = crypto.randomUUID();
    folder = "root";
    const support = supportKey();
    await draw(support, screenSize("key:0"));
    edit((c) => {
      const count = Object.keys(c.profiles).length + 1;
      c.profiles[id] = copyOf
        ? { ...structuredClone(copyOf), apps: undefined, name: t("app.profileCopy", { name: copyOf.name }) }
        : { name: t("app.profileNumber", { n: count }), folders: { root: { "key:0": support } } };
      c.active_profile = id;
    });
  }

  function deleteProfile() {
    if (!confirmed("profile")) return;
    folder = "root";
    edit((c) => {
      delete c.profiles[c.active_profile];
      c.active_profile = Object.keys(c.profiles)[0];
    });
  }

  /** Adds or removes a program that brings up the current profile. */
  function setApps(apps) {
    edit((_, p) => (p.apps = apps.length ? apps : undefined));
  }

  function addApp(event) {
    const name = event.target.value.trim();
    event.target.value = "";
    if (name && !profile.apps?.includes(name)) setApps([...(profile.apps ?? []), name]);
  }

  const FILES = [{ name: "DeckFlux", extensions: ["json"] }];

  async function exportProfiles() {
    try {
      const path = await saveDialog({ filters: FILES, defaultPath: "deckflux-profiles.json" });
      if (path) await invoke("export_config", { path });
    } catch (e) {
      error = String(e);
    }
  }

  async function chooseImport(defaultPath) {
    try {
      const path = await open({ filters: FILES, multiple: false, defaultPath });
      if (!path) return;
      const { profiles, skipped } = await invoke("read_export", { path });
      incoming = { profiles, skipped, effects: effects(profiles) };
    } catch (e) {
      error = String(e);
    }
  }

  async function acceptImport() {
    const { profiles } = incoming;
    if (!profiles || typeof profiles !== "object") {
      incoming = null;
      return;
    }
    incoming = null;
    const next = structuredClone(config);
    for (const id of addProfiles(next, profiles)) {
      const profile = next.profiles[id];
      if (!profile) continue;
      // Draw the screens again, so each shows what it really holds.
      for (const controls of Object.values(profile.folders))
        for (const [control, b] of Object.entries(controls)) {
          const size = screenSize(control);
          // Never keep a picture that came with the file.
          delete b.image;
          delete b.on_image;
          if (size) await draw(b, size).catch(() => {});
        }
    }
    await save(next);
  }

  /** `run: calc.exe` with the action's name in the current language. */
  function effectLine(line) {
    const [id, ...rest] = line.split(": ");
    return `${actionTitle(id)}: ${rest.join(": ")}`;
  }

  // The steps of the first-start tour after the choice of keys.
  let tour = $state("");

  async function finishWelcome(chosen) {
    const first = firstRun;
    tour = chosen.includes("ai") ? "ai" : chosen.includes("discord") ? "discord" : "tips";
    firstRun = false;
    const next = structuredClone($state.snapshot(config));
    const controls = next.profiles[next.active_profile].folders.root;
    const mac = navigator.userAgent.includes("Mac");
    applyStarters(controls, chosen, layout.keys, t, mac);
    // Only a new configuration has the built-in name; later names are the user's.
    if (first) next.profiles[next.active_profile].name = t("app.defaultProfile");
    await save(next);
    await redrawAll();
    if (tour === "ai") await refreshClaude();
  }

  function nextStep() {
    const after = tour === "ai" && starters.includes("discord") ? "discord" : "tips";
    tour = tour === "tips" ? "" : after;
  }

  async function checkUpdate() {
    try {
      newer = (await invoke("check_update")) ?? "";
    } catch (e) {
      error = String(e);
    }
  }

  async function selectDeck(id) {
    folder = "root";
    selected = "key:0";
    try {
      await invoke("select_deck", { id });
      await refresh();
    } catch (e) {
      error = String(e);
    }
  }

  function setHome(patch) {
    edit((c) => (c.home_assistant = { url: "", token: "", ...c.home_assistant, ...patch }));
  }

  function setObs(patch) {
    edit((c) => (c.obs = { mode: "auto", port: 4455, password: "", ...c.obs, ...patch }));
  }

  function setDiscord(patch) {
    edit((c) => (c.discord = { client_id: "", show_members: true, show_avatars: true, hide_names: false, ...c.discord, ...patch }));
  }

  let bridge = $state.raw(null);
  let bridgeError = $state("");
  let bridgeBusy = $state(false);
  let obsMode = $derived(config?.obs?.mode ?? "auto");
  // The one-click offer on the main page, until it is turned down.
  let obsDeclined = $state(localStorage.getItem("obs-offer") === "no");
  let obsAdded = $state(false);
  let obsOffer = $derived(
    !obsDeclined && obsMode !== "websocket" && bridge?.installed && bridge.packaged &&
      (bridge.status !== "current" || obsAdded),
  );

  function declineObs() {
    localStorage.setItem("obs-offer", "no");
    obsDeclined = true;
  }

  async function installOffered() {
    await checkBridge("install");
    obsAdded = bridge?.status === "current";
    // A refusal leaves the offer in place, to try again.
    if (!bridge) {
      const why = bridgeError;
      await checkBridge("status");
      bridgeError = why;
    }
  }

  async function checkBridge(task) {
    bridgeBusy = true;
    bridgeError = "";
    try {
      bridge = await invoke("obs_bridge", { task });
      if (task === "probe" && !bridge.detected) bridgeError = "error.obsBridgeOffline";
    } catch (e) {
      bridge = null;
      bridgeError = String(e);
    } finally {
      bridgeBusy = false;
    }
  }

  let claude = $state.raw({ hooks: false, statusline: false, error: "" });
  async function refreshClaude() {
    try {
      claude = await invoke("claude_integration");
    } catch (e) {
      claude = { hooks: false, statusline: false, error: String(e) };
    }
  }
  $effect(() => {
    if (settings) {
      refreshClaude();
      checkBridge("status");
    }
  });
  function toggleAgents(event) {
    const on = event.target.checked;
    edit((c) => {
      const old = c.agents ?? { port: 45870, token: "" };
      c.agents = {
        ...old,
        enabled: on,
        token: old.token || crypto.randomUUID().replaceAll("-", ""),
      };
    }).then(() => refreshClaude());
  }
  async function claudeAction(name, args) {
    let failure = "";
    try {
      await invoke(name, args);
    } catch (e) {
      failure = String(e);
    }
    await refreshClaude();
    if (failure) claude = { ...claude, error: failure };
  }

  async function toggleAutostart(event) {
    try {
      await (event.target.checked ? enable() : disable());
      autostart = await isEnabled();
      event.target.checked = autostart;
    } catch (e) {
      error = String(e);
      event.target.checked = autostart;
    }
  }
</script>

<svelte:window
  onkeydown={keydown}
  oncontextmenu={noBrowserMenu}
  onpointerdown={(e) => {
    if (!e.target.closest(".context")) menu = null;
    // A click on empty space drops the selection.
    if (!e.target.closest("button, input, select, textarea, label, header, aside, .context, .modal")) {
      // Let a text field that is being edited save first.
      document.activeElement?.blur();
      selected = "";
    }
  }}
  onblur={() => (menu = null)}
/>

{#if menu}
  <div class="context" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" disabled={!controls[selected]} onclick={() => pickFromMenu(copy)}>
      <Icon name="copy" size={15} />{t("common.copy")}
    </button>
    <button role="menuitem" disabled={!clipboard} onclick={() => pickFromMenu(paste)}>
      <Icon name="clipboard" size={15} />{t("common.paste")}
    </button>
    <button
      role="menuitem"
      disabled={!controls[selected]}
      onclick={() => pickFromMenu(() => put(selected, {}))}
    >
      <Icon name="trash" size={15} />{t("common.delete")}
    </button>
  </div>
{/if}

{#if (tour === "pick" || (firstRun && !tour)) && config && !loadError}
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="welcome-title">
    <div>
      <h2 id="welcome-title">{t("welcome.title")}</h2>
      <p>{t("welcome.text")}</p>
      {#if loadError || error}
        <p class="error" role="alert">
          {loadError ? t("error.config", { detail: loadError }) : errorText(error)}
        </p>
      {/if}
      {#each Object.keys(STARTERS) as id (id)}
        <label class="check card">
          <input type="checkbox" bind:group={starters} value={id} />
          {t(`welcome.${id}`)}
        </label>
      {/each}
      <div class="buttons">
        <button onclick={() => finishWelcome([])}>{t("welcome.skip")}</button>
        <button class="primary" disabled={!starters.length} onclick={() => finishWelcome(starters)}>{t("welcome.start")}</button>
      </div>
    </div>
  </div>
{:else if tour && config}
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="tour-title">
    <div>
      <h2 id="tour-title">{t(`welcome.${tour}Title`)}</h2>
      {#if loadError || error}
        <p class="error" role="alert">
          {loadError ? t("error.config", { detail: loadError }) : errorText(error)}
        </p>
      {/if}
      {#if tour === "ai"}
        {#if config.agents?.enabled}
          <AiSetup {claude} onaction={claudeAction} />
        {:else}
          <p>{t("welcome.aiText")}</p>
          <label class="check">
            <input type="checkbox" checked={false} onchange={toggleAgents} />
            {t("app.agentsEnabled")}
          </label>
        {/if}
      {:else if tour === "discord"}
        <p>{t("welcome.discordText")}</p>
        <DiscordWizard settings={config.discord} onchange={setDiscord} />
      {:else}
        <ul>
          <li>{t("welcome.tipKey")}</li>
          <li>{t("welcome.tipKnob")}</li>
          <li>{t("welcome.tipDrag")}</li>
          <li>{t("welcome.tipPages")}</li>
          <li>{t("welcome.tipTray")}</li>
        </ul>
      {/if}
      <div class="buttons">
        {#if tour !== "tips"}<button onclick={() => (tour = "")}>{t("welcome.later")}</button>{/if}
        <button class="primary" onclick={nextStep}>{t(tour === "tips" ? "welcome.done" : "welcome.next")}</button>
      </div>
    </div>
  </div>
{/if}

{#if incoming}
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="import-title">
    <div>
      <h2 id="import-title">{t("import.title")}</h2>
      <p>{Object.values(incoming.profiles).map((p) => p.name).join(", ")}</p>
      {#if incoming.skipped.length}
        <p>{t("import.skipped")}</p>
        <ul>
          {#each incoming.skipped as line}
            <li>{line}</li>
          {/each}
        </ul>
      {/if}
      {#if incoming.effects.length}
        <p>{t("import.warning")}</p>
        <ul>
          {#each incoming.effects as line (line)}
            <li>{effectLine(line)}</li>
          {/each}
        </ul>
      {/if}
      <div class="buttons">
        <button onclick={() => (incoming = null)}>{t("common.cancel")}</button>
        <button onclick={acceptImport}>{t("import.accept")}</button>
      </div>
    </div>
  </div>
{:else if settings && config}
  <div class="modal" role="dialog" aria-modal="true" aria-labelledby="settings-title">
    <div class="settings">
      <header>
        <h2 id="settings-title">{t("app.settings")}</h2>
        <button onclick={() => (settings = false)}>{t("common.close")}</button>
      </header>
      {#if loadError || error}
        <p class="error" role="alert">
          {loadError ? t("error.config", { detail: loadError }) : errorText(error)}
        </p>
      {/if}
      {#if secretRefused}
        <p class="hint" role="status">{t(config.plain_secrets ? "settings.secretsPlain" : "settings.secretsRefused")}</p>
        <label class="check">
          <input type="checkbox" checked={!!config.plain_secrets} onchange={(e) => edit((c) => (c.plain_secrets = e.target.checked))} />
          {t("settings.allowPlain")}
        </label>
      {/if}
      <div class="columns">
        <section>
          <h3>{t("settings.general")}</h3>
          <label>
            {t("app.language")}
            <select
              value={config.language ?? ""}
              onchange={(e) => edit((c) => (c.language = e.target.value || undefined))}
            >
              <option value="">{t("app.languageAuto")}</option>
              {#each Object.entries(LANGUAGES) as [code, texts] (code)}
                <option value={code}>{texts._name}</option>
              {/each}
            </select>
          </label>
          <label class="check">
            <input type="checkbox" checked={autostart} onchange={toggleAutostart} />
            {t("app.autostart")}
          </label>
          <button onclick={() => invoke("open_logs")}>{t("app.openLogs")}</button>
          <button onclick={exportProfiles}>{t("app.export")}</button>
          <button onclick={() => chooseImport()}>{t("app.import")}</button>
          <button onclick={async () => chooseImport(await invoke("backups_folder"))}>{t("app.restore")}</button>
          <button title={t("app.updateHint")} onclick={checkUpdate}>{t("app.checkUpdate")}</button>
          {#if newer}
            <button onclick={() => invoke("open_releases")}>{t("app.updateFound", { version: newer })}</button>
          {:else if newer === ""}
            <p class="hint">{t("app.upToDate", { version })}</p>
          {/if}
        </section>
        <section>
          <h3>{t("settings.deck")}</h3>
          {#if deck}
            <label>
              {t("app.deckName")}
              <input
                value={config.deck_names?.[deck.id] ?? ""}
                placeholder={deck.name}
                onchange={(e) =>
                  edit((c) => {
                    c.deck_names = { ...c.deck_names, [deck.id]: e.target.value.trim() };
                    if (!c.deck_names[deck.id]) delete c.deck_names[deck.id];
                  })}
              />
            </label>
          {/if}
          {#if deck?.id === "screen"}
            <label>
              {t("app.panelSize")}
              <select value={deck.keys} onchange={(e) => invoke("set_panel_size", { keys: Number(e.target.value) })}>
                {#each [[6, "3 × 2"], [15, "5 × 3"], [32, "8 × 4"]] as [keys, name] (keys)}
                  <option value={keys}>{name}</option>
                {/each}
              </select>
            </label>
          {/if}
          <label>
            {t("app.brightness", { n: config.brightness })}
            <input
              type="range"
              min="5"
              max="100"
              value={config.brightness}
              onchange={(e) => edit((c) => (c.brightness = Number(e.target.value)))}
            />
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={!!config.night}
              onchange={(e) => edit((c) => (c.night = e.target.checked ? { from: 22, to: 7, brightness: 15 } : undefined))}
            />
            {t("app.night")}
          </label>
          {#if config.night}
            <p class="hint">{t("app.nightHint")}</p>
            <div class="hours">
              {#each ["from", "to"] as end (end)}
                <label>
                  {t(`app.night_${end}`)}
                  <select value={config.night[end]} onchange={(e) => edit((c) => (c.night[end] = Number(e.target.value)))}>
                    {#each Array.from({ length: 24 }, (_, h) => h) as h (h)}
                      <option value={h}>{h}:00</option>
                    {/each}
                  </select>
                </label>
              {/each}
            </div>
            <label>
              {t("app.nightBrightness", { n: config.night.brightness })}
              <input
                type="range"
                min="5"
                max="100"
                value={config.night.brightness}
                onchange={(e) => edit((c) => (c.night.brightness = Number(e.target.value)))}
              />
            </label>
          {/if}
          <label>
            {t("app.sleep")}
            <select value={config.sleep_after ?? 0} onchange={(e) => edit((c) => (c.sleep_after = Number(e.target.value)))}>
              <option value={0}>{t("app.never")}</option>
              {#each [1, 5, 15, 30, 60] as n (n)}
                <option value={n}>{t("summary.minutes", { n })}</option>
              {/each}
            </select>
          </label>
          <button onclick={() => { settings = false; starters = []; tour = "pick"; }}>{t("app.runTour")}</button>
          <label class="check">
            <input type="checkbox" checked={!config.fixed_pages} onchange={(e) => edit((c) => (c.fixed_pages = !e.target.checked))} />
            {t("app.swipePages")}
          </label>
        </section>
        <section>
          <h3>{t("settings.integrations")}</h3>
          <label>
            {t("obs.mode")}
            <select value={obsMode} onchange={(e) => setObs({ mode: e.target.value })}>
              {#each ["auto", "native", "websocket"] as mode}
                <option value={mode} disabled={mode === "native" && bridgeError === "error.obsUnsupported"}>{t("obs." + mode)}</option>
              {/each}
            </select>
          </label>
          {#if obsMode !== "websocket"}
            <p class="hint">{t("obs.setup")}</p>
            {#if bridge}
              <small aria-live="polite">
                {t("obs." + bridge.status)} {t(bridge.running ? "obs.running" : "obs.stopped")}
                {t(bridge.detected ? "obs.ready" : "obs." + bridge.connection + "State")}
              </small>
              {#if !bridge.packaged}<small>{t("error.obsPackage")}</small>{/if}
            {/if}
            <div class="agents-actions">
              <button disabled={bridgeBusy} onclick={() => checkBridge("probe")}>{t("obs.check")}</button>
              {#if bridge?.packaged && bridge.status !== "current"}
                <button disabled={bridgeBusy || bridge.running} onclick={() => checkBridge("install")}>
                  {t(bridge.status === "absent" ? "obs.install" : "obs.update")}
                </button>
              {/if}
              {#if bridge && bridge.status !== "absent"}
                <button disabled={bridgeBusy || bridge.running} onclick={() => checkBridge("remove")}>{t("obs.remove")}</button>
              {/if}
            </div>
            {#if bridgeError}<small role="alert">{errorText(bridgeError)}</small>{/if}
          {/if}
          {#if obsMode !== "native"}
            <details open={obsMode === "websocket"}>
              <summary>{t("obs.socket")}</summary>
              <p class="hint">{t("obs.socketHint")}</p>
              <label>
                {t("app.obsPort")}
                <input
                  type="number"
                  min="1"
                  max="65535"
                  value={config.obs?.port ?? 4455}
                  onchange={(e) => setObs({ port: Math.min(65535, Math.max(1, Math.round(Number(e.target.value)) || 4455)) })}
                />
              </label>
              <label>
                {t("app.obsPassword")}
                <input
                  type="password"
                  value={config.obs?.password ?? ""}
                  onchange={(e) => setObs({ password: e.target.value })}
                />
              </label>
            </details>
          {/if}
          <label>
            {t("app.homeUrl")}
            <input
              placeholder="http://homeassistant.local:8123"
              value={config.home_assistant?.url ?? ""}
              onchange={(e) => setHome({ url: e.target.value.trim() })}
            />
          </label>
          <label>
            {t("app.homeToken")}
            <input
              type="password"
              value={config.home_assistant?.token ?? ""}
              onchange={(e) => setHome({ token: e.target.value.trim() })}
            />
          </label>
        </section>
        <section class="wide">
          <DiscordWizard settings={config.discord} onchange={setDiscord} />
        </section>
        <section>
          <h3>{t("settings.agents")}</h3>
          <label class="check">
            <input type="checkbox" checked={!!config.agents?.enabled} onchange={toggleAgents} />
            {t("app.agentsEnabled")}
          </label>
          {#if config.agents?.enabled}
            <AiSetup {claude} onaction={claudeAction} />
            <details>
              <summary>{t("ai.advanced")}</summary>
              <label>
                {t("app.agentsPort")}
                <input
                  type="number"
                  min="1"
                  max="65535"
                  value={config.agents.port}
                  onchange={(e) =>
                    edit((c) => {
                      c.agents = {
                        ...c.agents,
                        port: Math.min(65535, Math.max(1, Math.round(Number(e.target.value)) || 45870)),
                      };
                    })}
                />
              </label>
              <p class="hint">{t("app.agentsHint", { port: config.agents.port })}</p>
            </details>
          {/if}
        </section>
      </div>
    </div>
  </div>
{/if}

{#if config}
  <div class="app">
    <header>
      <strong><span class="logo" aria-hidden="true"></span>DeckFlux</strong>
      {#if decks.length > 1}
        <select aria-label={t("app.deck")} value={deck?.id} onchange={(e) => selectDeck(e.target.value)}>
          {#each decks as d (d.id)}
            <option value={d.id}>{deckName(d)}</option>
          {/each}
        </select>
      {:else}
        <span class="status" class:on={deck}>{deck ? deckName(deck) : t(deckError ? "app.deckBusy" : "app.noDeck")}</span>
      {/if}
      <span class="space"></span>
      <button aria-label={t("app.undo")} title={t("app.undo")} disabled={!undoable} onclick={undo}>
        <Icon name="undo" size={16} />
      </button>
      <button aria-label={t("app.redo")} title={t("app.redo")} disabled={!redoable} onclick={redo}>
        <span class="mirror"><Icon name="undo" size={16} /></span>
      </button>
      <select
        aria-label={t("app.profile")}
        value={config.active_profile}
        onchange={(e) => {
          folder = "root";
          edit((c) => (c.active_profile = e.target.value));
        }}
      >
        {#each Object.entries(config.profiles) as [id, p] (id)}
          <option value={id}>{p.name}</option>
        {/each}
      </select>
      <details
        onfocusout={() => (confirming = "")}
        ontoggle={(e) => e.target.open && invoke("open_programs").then((l) => (programs = l.filter((p) => p !== "deckflux.exe")))}
      >
        <summary aria-label={t("app.profileOptions")} title={t("app.profileOptions")}>⋯</summary>
        <div class="menu">
          <label>
            {t("app.profileName")}
            <input
              value={profile.name}
              onchange={(e) => edit((_, p) => (p.name = e.target.value.trim() || p.name))}
            />
          </label>
          <label>
            {t("app.profileApps")}
            <input list="open-programs" placeholder="obs64.exe" onchange={addApp} />
          </label>
          <datalist id="open-programs">
            {#each programs as program (program)}
              <option value={program}></option>
            {/each}
          </datalist>
          {#each profile.apps ?? [] as app (app)}
            <button title={t("common.delete")} onclick={() => setApps(profile.apps.filter((a) => a !== app))}>
              {app} ✕
            </button>
          {/each}
          {#if decks.length > 1 && profile.apps?.length}
            <label>
              {t("app.profileDeck")}
              <select
                value={profile.deck ?? ""}
                onchange={(e) => edit((_, p) => (p.deck = e.target.value || undefined))}
              >
                <option value="">{t("app.allDecks")}</option>
                {#each decks as d (d.id)}
                  <option value={d.id}>{deckName(d)}</option>
                {/each}
              </select>
            </label>
          {/if}
          <button onclick={() => addProfile()}>{t("app.newProfile")}</button>
          <button onclick={() => addProfile(profile)}>{t("app.duplicateProfile")}</button>
          <button disabled={Object.keys(config.profiles).length < 2} onclick={deleteProfile}>
            {t(confirming === "profile" ? "app.confirmDelete" : "app.deleteProfile")}
          </button>
        </div>
      </details>
      <button aria-label={t("app.panel")} title={t("app.panel")} onclick={() => invoke("open_panel")}>
        <Icon name="monitor" size={16} />
      </button>
      <button aria-label={t("app.settings")} title={t("app.settings")} onclick={() => (settings = true)}>
        <Icon name="settings" size={16} />
      </button>
    </header>

    <main>
      {#if deckError}
        <p class="error" role="alert">{t("app.deckBusyHint")} ({deckError})</p>
      {/if}
      {#if loadError || error}
        <p class="error" role="alert">
          {loadError ? t("error.config", { detail: loadError }) : errorText(error)}
        </p>
      {/if}
      {#if obsOffer}
        <div class="offer" aria-live="polite">
          <span>
            {t(obsAdded ? "obs.added" : bridge.status === "absent" ? "obs.offer" : "obs.offerUpdate")}
            {#if bridgeError}<small role="alert">{errorText(bridgeError)}</small>{/if}
          </span>
          {#if !obsAdded}
            <button class="primary" disabled={bridgeBusy} onclick={installOffered}>
              {t(bridge.status === "absent" ? "obs.install" : "obs.update")}
            </button>
          {/if}
          <button onclick={obsAdded ? () => (obsAdded = false) : declineObs}>
            {t(obsAdded ? "common.close" : "welcome.later")}
          </button>
        </div>
      {/if}
      <nav aria-label={t("app.folders")}>
        <button class:on={folder === "root"} onclick={() => openFolder("root")}>
          <Icon name="house" size={15} />{t("app.home")}
        </button>
        {#each pages as name (name)}
          <button
            class:on={folder === name}
            draggable="true"
            title={t("app.pageDrag")}
            ondragstart={(e) => e.dataTransfer.setData("application/x-deckflux-page", name)}
            ondragover={(e) => e.dataTransfer.types.includes("application/x-deckflux-page") && e.preventDefault()}
            ondrop={(e) => dropPage(e, name)}
            onclick={() => openFolder(name)}
          >
            <Icon name="layers" size={15} />{name}
          </button>
        {/each}
        {#each folders as name (name)}
          <button class:on={folder === name} onclick={() => openFolder(name)}>
            <Icon name="folder" size={15} />{name}
          </button>
        {/each}
        <select class="add" aria-label={t("app.newPage")} title={t("app.newPageHint")} value="" onchange={(e) => {
          if (e.target.value !== "blank") return addTemplate(e);
          e.target.value = "";
          newPage();
        }}>
          <option value="">{t("app.newPage")}</option>
          <option value="blank">{t("app.blankPage")}</option>
          <optgroup label={t("app.template")}>
            {#each Object.keys(PAGES) as id (id)}
              <option value={id}>{t(`page.${id}`)}</option>
            {/each}
          </optgroup>
        </select>
      {#if folder !== "root"}
        <div class="pagebar" role="toolbar" aria-label={t("app.pageOptions")}>
          <input aria-label={t("app.folderName")} title={t("app.renameFolder")} value={folder} onchange={renameFolder} />
          {#if pages.includes(folder)}
            <button title={t("app.pageEarlier")} aria-label={t("app.pageEarlier")} disabled={pages[0] === folder} onclick={() => movePage(-1)}>← {t("app.pageMoveLeft")}</button>
            <button title={t("app.pageLater")} aria-label={t("app.pageLater")} disabled={pages.at(-1) === folder} onclick={() => movePage(1)}>{t("app.pageMoveRight")} →</button>
            <button title={t("app.copyPage")} aria-label={t("app.copyPage")} onclick={copyPage}>
              <Icon name="copy" size={15} />{t("app.copyPage")}
            </button>
          {/if}
          <button onclick={deleteFolder} onblur={() => (confirming = "")}>
            <Icon name="trash" size={15} />
            {t(confirming === "folder" ? "app.confirmDelete" : pages.includes(folder) ? "app.deletePage" : "app.deleteFolder")}
          </button>
        </div>
      {/if}
      </nav>
      <Deck
        {layout}
        name={deck ? deckName(deck) : ""}
        {controls}
        profiles={config.profiles}
        {selected}
        {pressed}
        values={shown}
        onselect={(control) => (selected = control)}
        onmove={move}
        onassign={assign}
        onmenu={openMenu}
      />
      {#if !Object.keys(controls).length}
        <p class="hint">{t("app.hint")}</p>
      {/if}
    </main>

    <aside aria-label={t("app.selectedControl")}>
      {#if !selected}
        <p class="hint">{t("app.nothingSelected")}</p>
      {:else}
        <Inspector
          control={selected}
          binding={controls[selected] ?? {}}
          profiles={config.profiles}
          folders={navTargets}
          canPaste={!!clipboard}
          onupdate={update}
          onnewfolder={newFolder}
          oncopy={copy}
          onpaste={paste}
          onclear={() => put(selected, {})}
          {knobBar}
          knobNumber={Number(knobOf) + 1}
          onknobbar={setKnobBar}
          onfile={pickFile}
          onstyleall={styleAll}
          holds={layout.holds}
        />
      {/if}
    </aside>
  </div>
{/if}

<style>
  .modal {
    position: fixed;
    inset: 0;
    z-index: 3;
    display: grid;
    place-items: center;
    background: #000a;
    backdrop-filter: blur(3px);
  }
  .modal > div {
    width: min(480px, 90vw);
    max-height: 80vh;
    overflow: auto;
    padding: 1.25rem;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 14px;
    box-shadow: 0 24px 64px #000c;
  }
  .modal .check {
    flex-direction: row;
    align-items: center;
  }
  .modal .card {
    gap: 0.7rem;
    margin-bottom: 0.5rem;
    padding: 0.7rem 0.85rem;
    border: 1px solid var(--line);
    border-radius: 10px;
    color: var(--text);
    cursor: pointer;
  }
  .modal .card:hover {
    border-color: #4a5366;
  }
  .modal .card:has(:checked) {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .modal li {
    overflow-wrap: anywhere;
  }
  .modal .buttons {
    margin-top: 0.75rem;
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
  }
  .modal > div.settings {
    width: min(820px, 94vw);
    max-height: 90vh;
  }
  .settings header {
    justify-content: space-between;
    padding: 0 0 0.75rem;
    background: transparent;
    border: 0;
  }
  .settings h2 {
    margin: 0;
    font-size: 18px;
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 0 1.5rem;
    align-items: start;
  }
  .columns section {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }
  .columns section.wide {
    grid-column: 1 / -1;
    margin-top: 0.75rem;
  }
  .columns h3 {
    margin: 0.5rem 0;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--muted);
  }
  .columns .check {
    flex-direction: row;
    align-items: center;
  }
  .hours {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.5rem;
  }
  .agents-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
  }
  .mirror {
    display: inline-flex;
    transform: scaleX(-1);
  }
  .app {
    display: grid;
    grid-template: "header header" auto "main aside" minmax(0, 1fr) / minmax(0, 1fr) 340px;
    height: 100vh;
  }
  header {
    grid-area: header;
    display: flex;
    align-items: center;
    gap: 0.6rem;
    padding: 0.6rem 1rem;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
  }
  /* Every control in the bar is the same height. */
  header button,
  header select {
    height: 2.2rem;
  }
  header button {
    min-width: 2.2rem;
  }
  strong {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    font-size: 15px;
    letter-spacing: 0.01em;
  }
  .logo {
    width: 14px;
    height: 14px;
    background:
      linear-gradient(var(--accent) 0 0) 0 0, linear-gradient(var(--accent) 0 0) 100% 0,
      linear-gradient(var(--accent) 0 0) 0 100%, linear-gradient(#fff 0 0) 100% 100%;
    background-size: 6px 6px;
    background-repeat: no-repeat;
  }
  .status {
    border: 1px solid var(--line);
    border-radius: 99px;
    padding: 0.15rem 0.7rem;
    color: var(--muted);
  }
  .status::before {
    content: "○ ";
  }
  .status.on {
    color: var(--text);
  }
  .status.on::before {
    content: "● ";
    color: #4ade80;
  }
  .space {
    flex: 1;
  }
  details {
    position: relative;
  }
  summary {
    list-style: none;
    cursor: pointer;
    min-width: 2.2rem;
    height: 2.2rem;
    display: grid;
    place-items: center;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--control);
  }
  .menu {
    position: absolute;
    right: 0;
    top: calc(100% + 6px);
    z-index: 1;
    width: 230px;
    max-height: calc(100vh - 90px);
    overflow: auto;
    padding: 0.75rem;
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
    box-shadow: 0 12px 32px #000a;
  }
  .menu label {
    margin: 0 0 0.3rem;
  }
  .context {
    position: fixed;
    z-index: 2;
    width: 170px;
    padding: 0.3rem;
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: 0 12px 32px #000a;
  }
  .context button {
    display: flex;
    align-items: center;
    gap: 0.6rem;
    border-color: transparent;
    background: transparent;
  }
  .context button:hover:not(:disabled) {
    background: var(--control);
  }
  main {
    grid-area: main;
    overflow: auto;
    padding: 1.25rem;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.9rem;
  }
  nav {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    width: min(100%, 580px);
  }
  .pagebar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.35rem;
    width: 100%;
  }
  .pagebar input {
    flex: 1 1 140px;
    min-width: 0;
  }
  .pagebar button {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
  }
  nav button {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
  }
  nav .on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .hint {
    color: var(--muted);
    margin: 0;
  }
  .error {
    color: #fca5a5;
    margin: 0;
  }
  .offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.6rem;
    padding: 0.7rem 0.9rem;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 0.7rem;
  }
  .offer span {
    flex: 1 1 18rem;
  }
  .offer small {
    display: block;
    color: #fca5a5;
  }
  aside {
    grid-area: aside;
    overflow: auto;
    padding: 1.1rem;
    background: var(--panel);
    border-left: 1px solid var(--line);
  }
</style>
