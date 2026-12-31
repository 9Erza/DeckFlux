<script>
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { ACTIONS, COMMANDS, MEDIA, hotkeyFrom, newAction } from "./actions.js";
  import { PRESETS, presetAction } from "./presets.js";
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";

  let { action, profiles, folders, onchange, onnewfolder, onpreset, nested = false } = $props();

  const GROUPS = {
    Basics: ["hotkey", "text", "media", "run", "open", "close_program"],
    "Sound and system": ["microphone", "app_volume", "audio_output", "system", "mouse"],
    Deck: ["open_folder", "back", "switch_profile", "brightness"],
    Advanced: ["sequence", "toggle", "webhook"],
  };

  // Sequences and toggles cannot be nested in the editor.
  let choices = $derived(
    Object.entries(ACTIONS).filter(([id, a]) =>
      nested ? id !== "sequence" && id !== "toggle" : !a.stepOnly,
    ),
  );

  let query = $state("");
  const matches = (text) => text.toLowerCase().includes(query.trim().toLowerCase());

  let audio = $state.raw({ outputs: [], programs: [], error: "" });
  let needsAudio = $derived(["app_volume", "audio_output", "close_program"].includes(action?.id));
  $effect(() => {
    if (needsAudio) loadAudio();
  });
  async function loadAudio() {
    try {
      const [outputs, programs] = await invoke("audio_lists");
      audio = { outputs, programs, error: "" };
    } catch (e) {
      audio = { outputs: [], programs: [], error: String(e) };
    }
  }

  function set(name, value) {
    onchange({ ...action, params: { ...action.params, [name]: value } });
  }

  async function browse(name) {
    const path = await open({ multiple: false, directory: false });
    if (path) set(name, path);
  }

  function swapSteps(i, j) {
    const steps = [...action.params.steps];
    [steps[i], steps[j]] = [steps[j], steps[i]];
    set("steps", steps);
  }

  function toggleDevice(name, on) {
    const devices = action.params.devices.filter((d) => d !== name);
    set("devices", on ? [...devices, name] : devices);
  }

  function pick(id) {
    if (id !== action?.id) onchange(id ? newAction(id) : undefined);
  }

  function capture(event) {
    if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
    event.preventDefault();
    const keys = hotkeyFrom(event);
    if (keys) set("keys", keys);
  }
</script>

{#if nested}
  <label>
    Action
    <select value={action.id} onchange={(e) => pick(e.target.value)}>
      {#each choices as [id, { title }] (id)}
        <option value={id}>{title}</option>
      {/each}
    </select>
  </label>
{:else}
  <input type="search" placeholder="Search actions…" aria-label="Search actions" bind:value={query} />
  <div class="catalog">
    {#if !query}
      <button class="none" class:on={!action} aria-pressed={!action} onclick={() => pick("")}>
        <Icon name="ban" />No action
      </button>
    {/if}
    {#each Object.entries(GROUPS) as [group, ids] (group)}
      {@const shown = ids.filter((id) => matches(`${ACTIONS[id].title} ${group}`))}
      {#if shown.length}
        <h4>{group}</h4>
        <div class="tiles" role="group" aria-label={group}>
          {#each shown as id (id)}
            <button class:on={action?.id === id} aria-pressed={action?.id === id} onclick={() => pick(id)}>
              <Icon name={ACTIONS[id].icon} />{ACTIONS[id].title}
            </button>
          {/each}
        </div>
      {/if}
    {/each}
    {#if onpreset}
      <h4>Ready-made</h4>
      {#each Object.entries(PRESETS) as [set_, presets] (set_)}
        {@const shown = presets.filter(([title]) => matches(`${title} ${set_}`))}
        {#if shown.length}
          <details open={!!query}>
            <summary>{set_}</summary>
            <div class="tiles">
              {#each shown as preset (preset[0])}
                <button
                  onclick={() => {
                    query = "";
                    onpreset({ title: preset[0], icon: `lucide:${preset[1]}`, action: presetAction(preset) });
                  }}
                >
                  <Icon name={preset[1]} />{preset[0]}
                </button>
              {/each}
            </div>
          </details>
        {/if}
      {/each}
    {/if}
  </div>
{/if}

{#if audio.error && needsAudio}<p>{audio.error}</p>{/if}

{#if action?.id === "hotkey"}
  <label>
    Shortcut
    <input
      readonly
      placeholder="Click here, then press the keys"
      value={action.params.keys.join(" + ")}
      onkeydown={capture}
    />
  </label>
  <label>
    Or type it, for shortcuts that Windows grabs itself
    <input
      placeholder="meta+d"
      value={action.params.keys.join("+")}
      onchange={(e) => set("keys", e.target.value.split("+").map((k) => k.trim()).filter(Boolean))}
    />
  </label>
{:else if action?.id === "text"}
  <label>
    Text to type
    <textarea rows="3" value={action.params.text} onchange={(e) => set("text", e.target.value)}
    ></textarea>
  </label>
{:else if action?.id === "run"}
  <label>
    Program (name or full path)
    <input
      placeholder="notepad.exe"
      value={action.params.program}
      onchange={(e) => set("program", e.target.value.replace(/^"(.*)"$/, "$1"))}
    />
  </label>
  <button class="browse" onclick={() => browse("program")}>Browse…</button>
  <label>
    Arguments, one per line
    <textarea
      rows="2"
      value={(action.params.args ?? []).join("\n")}
      onchange={(e) => set("args", e.target.value.split("\n").filter(Boolean))}></textarea>
  </label>
{:else if action?.id === "open"}
  <label>
    Address or file path
    <input
      placeholder="https://…"
      value={action.params.target}
      onchange={(e) => set("target", e.target.value.replace(/^"(.*)"$/, "$1"))}
    />
  </label>
  <button class="browse" onclick={() => browse("target")}>Choose a file…</button>
{:else if action?.id === "app_volume" || action?.id === "close_program"}
  <label>
    Program
    <input
      list="programs"
      placeholder="spotify.exe"
      value={action.params.program}
      onchange={(e) => set("program", e.target.value.trim())}
    />
  </label>
  <datalist id="programs">
    {#each audio.programs as program (program)}
      <option value={program}></option>
    {/each}
  </datalist>
  {#if action.id === "app_volume"}
    <label>
      Command
      <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
        {#each Object.entries(COMMANDS.app_volume) as [id, { title }] (id)}
          <option value={id}>{title}</option>
        {/each}
      </select>
    </label>
    <p>Only programs that are playing sound are listed. Put “Louder” and “Quieter” on a knob.</p>
  {/if}
{:else if action?.id === "audio_output"}
  <p>
    Changes where Windows plays sound, for example from speakers to headphones. Tick two
    devices and each press switches to the other one. Tick one to always switch to it.
  </p>
  {#each [...new Set([...audio.outputs, ...action.params.devices])] as name (name)}
    <label class="check">
      <input
        type="checkbox"
        checked={action.params.devices.includes(name)}
        onchange={(e) => toggleDevice(name, e.target.checked)}
      />
      {name}
    </label>
  {/each}
{:else if action?.id === "webhook"}
  <label>
    Address
    <input placeholder="https://…" value={action.params.url} onchange={(e) => set("url", e.target.value.trim())} />
  </label>
  <label>
    Body (empty sends a GET, otherwise a POST)
    <textarea rows="3" value={action.params.body ?? ""} onchange={(e) => set("body", e.target.value)}></textarea>
  </label>
{:else if action?.id === "toggle"}
  {#each [["first", "First press"], ["second", "Next press"]] as [side, title] (side)}
    <fieldset>
      <legend>{title}</legend>
      <ActionFields action={action.params[side]} {profiles} {folders} nested onchange={(a) => set(side, a)} />
    </fieldset>
  {/each}
{:else if action?.id === "microphone" || action?.id === "mouse" || action?.id === "system"}
  <label>
    Command
    <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.entries(COMMANDS[action.id]) as [id, { title }] (id)}
        <option value={id}>{title}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "brightness"}
  <label>
    Change
    <select value={String(action.params.step)} onchange={(e) => set("step", Number(e.target.value))}>
      <option value="10">Brighter</option>
      <option value="-10">Dimmer</option>
    </select>
  </label>
{:else if action?.id === "wait"}
  <label>
    Milliseconds
    <input
      type="number"
      min="0"
      value={action.params.ms}
      onchange={(e) => set("ms", Math.max(0, Math.round(Number(e.target.value) || 0)))}
    />
  </label>
{:else if action?.id === "media"}
  <label>
    Command
    <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.entries(MEDIA) as [id, { title }] (id)}
        <option value={id}>{title}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "switch_profile"}
  <label>
    Switch to
    <select value={action.params.profile} onchange={(e) => set("profile", e.target.value)}>
      <option value="">Choose a profile…</option>
      {#each Object.entries(profiles) as [id, profile] (id)}
        <option value={id}>{profile.name}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "open_folder"}
  <label>
    Folder
    <select value={action.params.folder} onchange={(e) => set("folder", e.target.value)}>
      <option value="">Choose a folder…</option>
      {#each folders as folder (folder)}
        <option value={folder}>{folder}</option>
      {/each}
    </select>
  </label>
  {#if onnewfolder}
    <button onclick={onnewfolder}>Create new folder</button>
  {/if}
{:else if action?.id === "sequence"}
  <label>
    Pause between steps (ms)
    <input
      type="number"
      min="0"
      value={action.params.delay_ms}
      onchange={(e) => set("delay_ms", Math.max(0, Math.round(Number(e.target.value) || 0)))}
    />
  </label>
  {#each action.params.steps as step, i (i)}
    <fieldset>
      <legend>Step {i + 1}</legend>
      <ActionFields
        action={step}
        {profiles}
        {folders}
        nested
        onchange={(next) => set("steps", action.params.steps.with(i, next))}
      />
      <button aria-label="Move step up" disabled={i === 0} onclick={() => swapSteps(i, i - 1)}>↑</button>
      <button
        aria-label="Move step down"
        disabled={i === action.params.steps.length - 1}
        onclick={() => swapSteps(i, i + 1)}>↓</button>
      <button onclick={() => set("steps", action.params.steps.toSpliced(i, 1))}>Remove step</button>
    </fieldset>
  {/each}
  <button onclick={() => set("steps", [...action.params.steps, newAction("hotkey")])}>
    Add step
  </button>
{/if}

<style>
  input[type="search"] {
    width: 100%;
    box-sizing: border-box;
  }
  .catalog {
    margin-bottom: 1rem;
  }
  .none {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    width: 100%;
    margin-top: 0.6rem;
  }
  h4 {
    margin: 0.8rem 0 0.35rem;
    font-size: 12px;
    color: var(--muted);
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0.35rem;
  }
  summary {
    cursor: pointer;
    padding: 0.3rem 0;
  }
  p {
    color: var(--muted);
  }
  .check {
    flex-direction: row;
    align-items: center;
  }
  .tiles button {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    text-align: left;
  }
  .tiles .on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .browse {
    margin-bottom: 0.75rem;
  }
  fieldset {
    border: 1px solid var(--line);
    border-radius: 8px;
    margin: 0 0 0.75rem;
  }
</style>
