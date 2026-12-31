<script>
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { disable, enable, isEnabled } from "@tauri-apps/plugin-autostart";
  import ActionFields from "./ActionFields.svelte";
  import { ACTIONS, newAction } from "./actions.js";
  import { readIcon, renderImage } from "./render.js";

  // Shown while no deck is connected, so profiles can still be edited.
  const OFFLINE = {
    keys: 10, key_columns: 5, knobs: 4, key_image: [120, 120], strip_image: [176, 112],
  };

  let config = $state.raw(null);
  let deck = $state.raw(null);
  let error = $state("");
  let folder = $state("root");
  let selected = $state("key:0");
  let autostart = $state(false);

  let layout = $derived(deck ?? OFFLINE);
  let profile = $derived(config?.profiles[config.active_profile]);
  let controls = $derived(profile?.folders[folder] ?? {});
  let binding = $derived(controls[selected] ?? {});
  let folders = $derived(Object.keys(profile?.folders ?? {}).filter((f) => f !== "root"));

  const range = (n) => Array.from({ length: n }, (_, i) => i);

  async function refresh() {
    const state = await invoke("get_state");
    config = state.config;
    deck = state.deck;
    error = state.load_error ?? "";
    if (!config.profiles[config.active_profile]?.folders[folder]) folder = "root";
  }

  $effect(() => {
    refresh();
    isEnabled().then((on) => (autostart = on));
    const unlisten = listen("changed", refresh);
    return () => unlisten.then((stop) => stop());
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

  function titleOf(action) {
    return action ? (ACTIONS[action.id]?.title ?? action.id) : "";
  }

  async function update(patch) {
    const [name, control] = [folder, selected];
    const next = { ...controls[control], ...patch };
    const size = control.startsWith("strip-tap:")
      ? layout.strip_image
      : control.startsWith("key:")
        ? layout.key_image
        : null;
    if (size) {
      const label = next.label || (next.icon ? "" : titleOf(next.action));
      next.image = await renderImage(next.icon, label, size);
    }
    await edit((_, p) => {
      if (next.label || next.icon || next.action) p.folders[name][control] = next;
      else delete p.folders[name][control];
    });
  }

  async function pickIcon(event) {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file) return;
    try {
      await update({ icon: await readIcon(file) });
    } catch (e) {
      error = e.message;
    }
  }

  async function newFolder() {
    let i = 1;
    while (profile.folders[`Folder ${i}`]) i++;
    const name = `Folder ${i}`;
    const back = { action: newAction("back") };
    back.image = await renderImage(undefined, "Back", layout.key_image);
    await edit((_, p) => (p.folders[name] = { "key:0": back }));
    await update({ action: { ...newAction("open_folder"), params: { folder: name } } });
  }

  function deleteFolder() {
    const name = folder;
    if (!confirm(`Delete "${name}" and everything in it?`)) return;
    folder = "root";
    edit((_, p) => {
      delete p.folders[name];
      for (const bindings of Object.values(p.folders))
        for (const [control, b] of Object.entries(bindings))
          if (b.action?.id === "open_folder" && b.action.params.folder === name)
            delete bindings[control];
    });
  }

  function addProfile() {
    const id = crypto.randomUUID();
    folder = "root";
    edit((c) => {
      c.profiles[id] = { name: `Profile ${Object.keys(c.profiles).length + 1}`, folders: { root: {} } };
      c.active_profile = id;
    });
  }

  function deleteProfile() {
    if (!confirm(`Delete the profile "${profile.name}"?`)) return;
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

{#snippet slot(control, text, kind)}
  {@const b = controls[control]}
  <button
    class={kind}
    class:selected={selected === control}
    aria-pressed={selected === control}
    aria-label="{control}: {b?.label || titleOf(b?.action) || 'empty'}"
    onclick={() => (selected = control)}
  >
    {#if b?.image}
      <img src={b.image} alt="" />
    {:else}
      {b?.label || titleOf(b?.action) || text}
    {/if}
  </button>
{/snippet}

{#if config}
  <header>
    <span class="status" class:on={deck}>{deck ? deck.name : "No deck connected"}</span>
    <label>
      Profile
      <select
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
    </label>
    <input
      aria-label="Profile name"
      value={profile.name}
      onchange={(e) => edit((_, p) => (p.name = e.target.value || p.name))}
    />
    <button onclick={addProfile}>New profile</button>
    <button disabled={Object.keys(config.profiles).length < 2} onclick={deleteProfile}>Delete</button>
    <label>
      Brightness
      <input
        type="range"
        min="0"
        max="100"
        value={config.brightness}
        onchange={(e) => edit((c) => (c.brightness = Number(e.target.value)))}
      />
    </label>
    <label class="check">
      <input type="checkbox" checked={autostart} onchange={toggleAutostart} /> Start with system
    </label>
  </header>

  {#if error}<p class="error" role="alert">{error}</p>{/if}

  <main>
    <section>
      <nav>
        <button disabled={folder === "root"} onclick={() => (folder = "root")}>Home</button>
        {#each folders as name (name)}
          <button class:selected={folder === name} onclick={() => (folder = name)}>{name}</button>
        {/each}
        {#if folder !== "root"}<button onclick={deleteFolder}>Delete folder</button>{/if}
      </nav>

      <div class="grid" style:--columns={layout.key_columns}>
        {#each range(layout.keys) as i (i)}
          {@render slot(`key:${i}`, "", "key")}
        {/each}
      </div>

      <div class="grid" style:--columns={layout.knobs}>
        {#if layout.strip_image}
          {#each range(layout.knobs) as i (i)}
            {@render slot(`strip-tap:${i}`, "Strip", "strip")}
          {/each}
        {/if}
        {#each range(layout.knobs) as i (i)}
          <div class="knob">
            {@render slot(`knob-left:${i}`, "↺", "")}
            {@render slot(`knob-press:${i}`, "●", "")}
            {@render slot(`knob-right:${i}`, "↻", "")}
          </div>
        {/each}
      </div>

      {#if layout.strip_image}
        <div class="grid" style:--columns={2}>
          {@render slot("swipe-left", "← Swipe", "")}
          {@render slot("swipe-right", "Swipe →", "")}
        </div>
      {/if}
    </section>

    <aside aria-label="Selected control">
      <h2>{selected}</h2>
      {#if selected.startsWith("key:") || selected.startsWith("strip-tap:")}
        <label>
          Label
          <input value={binding.label ?? ""} onchange={(e) => update({ label: e.target.value })} />
        </label>
        <label>Icon <input type="file" accept="image/*" onchange={pickIcon} /></label>
        {#if binding.icon}
          <button onclick={() => update({ icon: undefined })}>Remove icon</button>
        {/if}
      {/if}
      <ActionFields
        action={binding.action}
        profiles={config.profiles}
        {folders}
        onchange={(action) => update({ action })}
        onnewfolder={newFolder}
      />
    </aside>
  </main>
{/if}

<style>
  :global(body) {
    margin: 0;
    padding: 1rem;
    background: #111827;
    color: #f1f5f9;
    font: 14px system-ui, sans-serif;
  }
  :global(input, select, textarea, button) {
    font: inherit;
    color: inherit;
    background: #1f2937;
    border: 1px solid #475569;
    border-radius: 6px;
    padding: 0.35rem 0.5rem;
  }
  :global(button) {
    cursor: pointer;
  }
  :global(button:disabled) {
    opacity: 0.4;
    cursor: default;
  }
  :global(:focus-visible) {
    outline: 2px solid #38bdf8;
  }
  :global(aside label) {
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
    margin-bottom: 0.75rem;
  }
  :global(fieldset) {
    border: 1px solid #334155;
    margin: 0 0 0.75rem;
  }
  header,
  nav {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    margin-bottom: 1rem;
  }
  .status::before {
    content: "○ ";
  }
  .status.on::before {
    content: "● ";
    color: #4ade80;
  }
  .error {
    color: #fca5a5;
  }
  main {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 18rem;
    gap: 1.5rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
    gap: 0.6rem;
    margin-bottom: 0.6rem;
  }
  .key {
    aspect-ratio: 1;
  }
  .strip {
    aspect-ratio: 176 / 112;
  }
  .key,
  .strip {
    background: #000;
    padding: 0;
    overflow: hidden;
  }
  img {
    width: 100%;
    height: 100%;
    display: block;
  }
  .knob {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 2px;
  }
  .knob button {
    padding: 0.35rem 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .selected {
    border-color: #38bdf8;
    box-shadow: 0 0 0 2px #38bdf8;
  }
</style>
