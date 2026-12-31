<script>
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
  import Deck from "./Deck.svelte";
  import Icon from "./Icon.svelte";
  import Inspector from "./Inspector.svelte";
  import { newAction } from "./actions.js";
  import { readIcon, renderImage } from "./render.js";

  // Shown while no deck is connected, so profiles can still be edited.
  const OFFLINE = {
    keys: 10, key_columns: 5, knobs: 4, key_image: [120, 120], strip_image: [176, 112],
  };

  let config = $state.raw(null);
  let deck = $state.raw(null);
  let loadError = $state("");
  let error = $state("");
  let folder = $state("root");
  let selected = $state("key:0");
  let clipboard = $state.raw(null);
  let autostart = $state(false);
  let confirming = $state("");
  let menu = $state.raw(null);

  let layout = $derived(deck ?? OFFLINE);
  let profile = $derived(config?.profiles[config.active_profile]);
  let controls = $derived(profile?.folders[folder] ?? {});
  let folders = $derived(Object.keys(profile?.folders ?? {}).filter((f) => f !== "root"));

  function screenSize(control, layout) {
    if (control.startsWith("key:")) return layout.key_image;
    if (control.startsWith("strip-tap:")) return layout.strip_image;
    return null;
  }

  async function refresh() {
    const state = await invoke("get_state");
    config = state.config;
    deck = state.deck;
    loadError = state.load_error ?? "";
    if (!config.profiles[config.active_profile]?.folders[folder]) folder = "root";
  }

  /** Redraws screens saved by an older version of the renderer. */
  async function redrawAll() {
    const next = structuredClone(config);
    let changed = false;
    for (const p of Object.values(next.profiles))
      for (const bindings of Object.values(p.folders))
        for (const [control, b] of Object.entries(bindings)) {
          const size = screenSize(control, layout);
          if (!size) continue;
          const image = await renderImage(b, size);
          changed ||= image !== (b.image ?? undefined);
          b.image = image;
        }
    if (changed) await save(next);
  }

  $effect(() => {
    refresh()
      .then(() => loadError || redrawAll())
      .catch((e) => (error = String(e)));
    isEnabled().then((on) => (autostart = on));
    const unlisten = listen("changed", refresh);
    const failures = listen("action-failed", (e) => (error = `Action failed: ${e.payload}`));
    return () => {
      unlisten.then((stop) => stop());
      failures.then((stop) => stop());
    };
  });

  async function save(next) {
    config = next;
    try {
      await invoke("save_config", { config: next });
      error = "";
    } catch (e) {
      error = String(e);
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
    const next = { ...binding };
    const size = screenSize(control, layout);
    delete next.image;
    if (size) next.image = await renderImage(next, size);
    await edit((_, p) => {
      const used = ["label", "icon", "color", "style", "action", "long_action"].some((k) => next[k]);
      if (used) p.folders[name][control] = next;
      else delete p.folders[name][control];
    });
  }

  function update(patch) {
    return put(selected, { ...controls[selected], ...patch }).catch((e) => (error = e.message));
  }

  /** Swaps two controls, so nothing is lost by dropping onto a used one. */
  async function move(from, to) {
    if (from === to || !controls[from]) return;
    const [source, target, name] = [controls[from], controls[to], folder];
    selected = to;
    await put(to, source, name);
    await put(from, target ?? {}, name);
  }

  /** Copies the selected screen's look, not its icon or text, to the other used keys. */
  async function styleAll() {
    const { color, style } = controls[selected] ?? {};
    const name = folder;
    for (const control of Object.keys(controls)) {
      if (!control.startsWith("key:") || control === selected) continue;
      const current = config.profiles[config.active_profile].folders[name][control];
      await put(control, { ...current, color, style }, name);
    }
  }

  function renameFolder(event) {
    const [from, to] = [folder, event.target.value.trim()];
    event.target.value = from;
    if (!to || to === from || to === "root" || profile.folders[to]) return;
    edit((_, p) => {
      p.folders[to] = p.folders[from];
      delete p.folders[from];
      // Point every button that opened it at the new name, sequences included.
      const fix = (a) => {
        if (a?.id === "open_folder" && a.params.folder === from) a.params.folder = to;
        if (a?.id === "sequence") a.params.steps.forEach(fix);
      };
      for (const bindings of Object.values(p.folders))
        for (const b of Object.values(bindings)) {
          fix(b.action);
          fix(b.long_action);
        }
    });
    folder = to;
  }

  async function pickFile(event) {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file) return;
    try {
      await update({ icon: await readIcon(file) });
    } catch (e) {
      error = e.message;
    }
  }

  function copy() {
    clipboard = controls[selected] ?? null;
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
    if (event.key === "Escape") menu = null;
    if (event.target.closest("input, textarea, select")) return;
    const command = event.ctrlKey || event.metaKey;
    if (command && event.key === "c") copy();
    else if (command && event.key === "v") paste();
    else if (event.key === "Delete") put(selected, {});
  }

  async function newFolder() {
    let i = 1;
    while (profile.folders[`Folder ${i}`]) i++;
    const name = `Folder ${i}`;
    const [control, from] = [selected, folder];
    await edit((_, p) => (p.folders[name] = {}));
    await put("key:0", { label: "Back", action: newAction("back") }, name);
    const action = { ...newAction("open_folder"), params: { folder: name } };
    await put(control, { ...config.profiles[config.active_profile].folders[from][control], action }, from);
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

  function deleteFolder() {
    if (!confirmed("folder")) return;
    const name = folder;
    folder = "root";
    edit((_, p) => {
      delete p.folders[name];
      for (const bindings of Object.values(p.folders))
        for (const [control, b] of Object.entries(bindings))
          if (b.action?.id === "open_folder" && b.action.params.folder === name)
            delete bindings[control];
    });
  }

  function addProfile(copyOf) {
    const id = crypto.randomUUID();
    folder = "root";
    edit((c) => {
      const count = Object.keys(c.profiles).length + 1;
      c.profiles[id] = copyOf
        ? { ...structuredClone(copyOf), name: `${copyOf.name} copy` }
        : { name: `Profile ${count}`, folders: { root: {} } };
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

  async function toggleAutostart(event) {
    try {
      await (event.target.checked ? enable() : disable());
      autostart = await isEnabled();
    } catch (e) {
      error = String(e);
    }
  }
</script>

<svelte:window
  onkeydown={keydown}
  oncontextmenu={noBrowserMenu}
  onpointerdown={(e) => {
    if (!e.target.closest(".context")) menu = null;
  }}
  onblur={() => (menu = null)}
/>

{#if menu}
  <div class="context" role="menu" style:left="{menu.x}px" style:top="{menu.y}px">
    <button role="menuitem" disabled={!controls[selected]} onclick={() => pickFromMenu(copy)}>
      <Icon name="copy" size={15} />Copy
    </button>
    <button role="menuitem" disabled={!clipboard} onclick={() => pickFromMenu(paste)}>
      <Icon name="clipboard" size={15} />Paste
    </button>
    <button
      role="menuitem"
      disabled={!controls[selected]}
      onclick={() => pickFromMenu(() => put(selected, {}))}
    >
      <Icon name="trash" size={15} />Delete
    </button>
  </div>
{/if}

{#if config}
  <div class="app">
    <header>
      <strong>DeckFlux</strong>
      <span class="status" class:on={deck}>{deck ? deck.name : "No deck connected"}</span>
      <span class="space"></span>
      <select
        aria-label="Profile"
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
      <details onfocusout={() => (confirming = "")}>
        <summary aria-label="Profile options" title="Profile options">⋯</summary>
        <div class="menu">
          <label>
            Profile name
            <input
              value={profile.name}
              onchange={(e) => edit((_, p) => (p.name = e.target.value.trim() || p.name))}
            />
          </label>
          <button onclick={() => addProfile()}>New profile</button>
          <button onclick={() => addProfile(profile)}>Duplicate profile</button>
          <button disabled={Object.keys(config.profiles).length < 2} onclick={deleteProfile}>
            {confirming === "profile" ? "Click again to delete" : "Delete profile"}
          </button>
        </div>
      </details>
      <details>
        <summary aria-label="Settings" title="Settings"><Icon name="settings" size={16} /></summary>
        <div class="menu">
          <label>
            Deck brightness: {config.brightness}%
            <input
              type="range"
              min="5"
              max="100"
              value={config.brightness}
              onchange={(e) => edit((c) => (c.brightness = Number(e.target.value)))}
            />
          </label>
          <label class="check">
            <input type="checkbox" checked={autostart} onchange={toggleAutostart} />
            Start with the system
          </label>
        </div>
      </details>
    </header>

    <main>
      {#if loadError || error}<p class="error" role="alert">{loadError || error}</p>{/if}
      <nav aria-label="Folders">
        <button class:on={folder === "root"} onclick={() => (folder = "root")}>
          <Icon name="house" size={15} />Home
        </button>
        {#each folders as name (name)}
          <button class:on={folder === name} onclick={() => (folder = name)}>
            <Icon name="folder" size={15} />{name}
          </button>
        {/each}
        {#if folder !== "root"}
          <input aria-label="Folder name" title="Rename this folder" value={folder} onchange={renameFolder} />
          <button onclick={deleteFolder} onblur={() => (confirming = "")}>
            {confirming === "folder" ? "Click again to delete" : "Delete folder"}
          </button>
        {/if}
      </nav>
      <Deck
        {layout}
        {controls}
        profiles={config.profiles}
        {selected}
        onselect={(control) => (selected = control)}
        onmove={move}
        onmenu={openMenu}
      />
      <p class="hint">Drag to move or swap, right-click to copy or delete.</p>
    </main>

    <aside aria-label="Selected control">
      <Inspector
        control={selected}
        binding={controls[selected] ?? {}}
        profiles={config.profiles}
        {folders}
        canPaste={!!clipboard}
        onupdate={update}
        onnewfolder={newFolder}
        oncopy={copy}
        onpaste={paste}
        onclear={() => put(selected, {})}
        onfile={pickFile}
        onstyleall={styleAll}
      />
    </aside>
  </div>
{/if}

<style>
  .app {
    display: grid;
    grid-template: "header header" auto "main aside" minmax(0, 1fr) / minmax(0, 1fr) 320px;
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
  strong {
    font-size: 15px;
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
  .menu .check {
    flex-direction: row;
    align-items: center;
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
  aside {
    grid-area: aside;
    overflow: auto;
    padding: 1.1rem;
    background: var(--panel);
    border-left: 1px solid var(--line);
  }
</style>
