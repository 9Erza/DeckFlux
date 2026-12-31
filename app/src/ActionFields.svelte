<script>
  import { open } from "@tauri-apps/plugin-dialog";
  import { ACTIONS, COMMANDS, MEDIA, SHORTCUTS, hotkeyFrom, newAction } from "./actions.js";
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";

  let { action, profiles, folders, onchange, onnewfolder, nested = false } = $props();

  // Sequences cannot be nested in the editor.
  let choices = $derived(
    Object.entries(ACTIONS).filter(([id, a]) => (nested ? id !== "sequence" : !a.stepOnly)),
  );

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

  const mac = navigator.userAgent.includes("Mac");

  function preset(shortcut) {
    if (shortcut) set("keys", (mac ? shortcut.replace("ctrl", "meta") : shortcut).split("+"));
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
  <div class="tiles" role="group" aria-label="Action">
    <button class:on={!action} aria-pressed={!action} onclick={() => pick("")}>
      <Icon name="ban" />None
    </button>
    {#each choices as [id, { title, icon }] (id)}
      <button class:on={action?.id === id} aria-pressed={action?.id === id} onclick={() => pick(id)}>
        <Icon name={icon} />{title}
      </button>
    {/each}
  </div>
{/if}

{#if action?.id === "hotkey"}
  <label>
    Common shortcuts
    <select onchange={(e) => preset(e.target.value)}>
      <option value="">Choose…</option>
      {#each Object.entries(SHORTCUTS) as [title, keys] (title)}
        <option value={keys}>{title}</option>
      {/each}
    </select>
  </label>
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
{:else if action?.id === "mouse" || action?.id === "system"}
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
  .tiles {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0.35rem;
    margin-bottom: 1rem;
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
