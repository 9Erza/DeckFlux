<script>
  import { ACTIONS, MEDIA, hotkeyFrom, newAction } from "./actions.js";
  import ActionFields from "./ActionFields.svelte";

  let { action, profiles, folders, onchange, onnewfolder, nested = false } = $props();

  // Sequences cannot be nested in the editor, and steps cannot open new folders.
  let choices = $derived(
    Object.entries(ACTIONS).filter(([id]) => !nested || id !== "sequence"),
  );

  function set(name, value) {
    onchange({ ...action, params: { ...action.params, [name]: value } });
  }

  function capture(event) {
    if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
    event.preventDefault();
    const keys = hotkeyFrom(event);
    if (keys) set("keys", keys);
  }
</script>

<label>
  Action
  <select
    value={action?.id ?? ""}
    onchange={(e) => onchange(e.target.value ? newAction(e.target.value) : undefined)}
  >
    <option value="">None</option>
    {#each choices as [id, { title }] (id)}
      <option value={id}>{title}</option>
    {/each}
  </select>
</label>

{#if action?.id === "hotkey"}
  <label>
    Keys (click, then press the combination)
    <input readonly value={action.params.keys.join(" + ")} onkeydown={capture} />
  </label>
  <label>
    …or type them, for combinations the system intercepts
    <input
      value={action.params.keys.join("+")}
      onchange={(e) => set("keys", e.target.value.split("+").map((k) => k.trim()).filter(Boolean))}
    />
  </label>
{:else if action?.id === "text"}
  <label>
    Text
    <textarea value={action.params.text} onchange={(e) => set("text", e.target.value)}></textarea>
  </label>
{:else if action?.id === "run"}
  <label>
    Program (full path or name)
    <input value={action.params.program} onchange={(e) => set("program", e.target.value)} />
  </label>
  <label>
    Arguments (one per line)
    <textarea
      value={(action.params.args ?? []).join("\n")}
      onchange={(e) => set("args", e.target.value.split("\n").filter(Boolean))}></textarea>
  </label>
{:else if action?.id === "open"}
  <label>
    URL or file path
    <input value={action.params.target} onchange={(e) => set("target", e.target.value)} />
  </label>
{:else if action?.id === "media"}
  <label>
    Command
    <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.entries(MEDIA) as [id, title] (id)}
        <option value={id}>{title}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "switch_profile"}
  <label>
    Profile
    <select value={action.params.profile} onchange={(e) => set("profile", e.target.value)}>
      <option value="">Choose…</option>
      {#each Object.entries(profiles) as [id, profile] (id)}
        <option value={id}>{profile.name}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "open_folder"}
  <label>
    Folder
    <select value={action.params.folder} onchange={(e) => set("folder", e.target.value)}>
      <option value="">Choose…</option>
      {#each folders as folder (folder)}
        <option value={folder}>{folder}</option>
      {/each}
    </select>
  </label>
  {#if onnewfolder}
    <button onclick={onnewfolder}>New folder</button>
  {/if}
{:else if action?.id === "sequence"}
  <label>
    Delay between steps (ms)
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
        onchange={(next) =>
          set("steps", next ? action.params.steps.with(i, next) : action.params.steps.toSpliced(i, 1))}
      />
    </fieldset>
  {/each}
  <button onclick={() => set("steps", [...action.params.steps, newAction("hotkey")])}>
    Add step
  </button>
{/if}
