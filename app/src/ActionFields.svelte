<script>
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { ACTIONS, ACTIVE_PROGRAM, PLAYING_PROGRAM, programTitle, COMMANDS, DIAL_STEPS, DIAL_GROUPS, MEDIA, STATS, actionTitle, commandTitle, hotkeyFrom, isTile, newAction, newDialMode, parseShortcut, shortcutText, ASSIGN } from "./actions.js";
  import { errorText, t } from "./i18n.svelte.js";
  import { PRESETS, presetAction } from "./presets.js";
  import ActionFields from "./ActionFields.svelte";
  import Icon from "./Icon.svelte";

  let { action, profiles, folders, onchange, onnewfolder, onpreset, onicon, nested = false, only, strip = false } = $props();

  const ZONES = Intl.supportedValuesOf("timeZone");

  /** What a sequence spends waiting, not counting what its steps take to run. */
  const sequenceSeconds = ({ steps, delay_ms }) =>
    (delay_ms * Math.max(0, steps.length - 1) + steps.reduce((sum, s) => sum + (s.id === "wait" ? s.params.ms : 0), 0)) / 1000;

  // What belongs together, the everyday first.
  const GROUPS = {
    basics: ["hotkey", "text", "run", "open", "close_program", "mouse", "system"],
    media: ["media", "now_playing", "app_volume", "audio_output", "audio_input", "microphone", "sound"],
    deck: ["open_folder", "back", "page", "switch_profile", "brightness"],
    knobs: ["dial"],
    live: ["monitor", "clock", "timer", "counter", "weather"],
    agents: ["agent"],
    discord: ["discord"],
    streaming: ["obs"],
    home: ["home_assistant"],
    online: ["status", "value", "command", "webhook"],
    advanced: ["sequence", "toggle"],
    plugins: ["plugin"],
  };

  // Sequences, toggles and dials cannot be nested in the editor.
  let choices = $derived(
    Object.entries(ACTIONS).filter(([id, a]) =>
      nested
        ? id !== "sequence" && id !== "toggle" && id !== "dial" && !isTile({ id })
        : !a.stepOnly,
    ),
  );

  let query = $state("");
  // The list of actions gives way to the chosen one's settings.
  let picking = $state(false);
  // One section of the list is open at a time, so it never fills the screen.
  let section = $state("");
  let browsing = $derived(!action || picking);
  const matches = (text) => text.toLowerCase().includes(query.trim().toLowerCase());

  let audio = $state.raw({ outputs: [], inputs: [], programs: [], error: "" });
  let dialModes = $derived(action?.id === "dial" ? action.params.modes : []);
  let needsAudio = $derived(
    ["app_volume", "audio_output", "audio_input", "close_program"].includes(action?.id) ||
      dialModes.some((m) => m.function === "app_volume"),
  );
  $effect(() => {
    if (needsAudio) loadAudio();
  });
  async function loadAudio() {
    try {
      const [outputs, inputs, programs] = await invoke("audio_lists");
      audio = { outputs, inputs, programs, error: "" };
    } catch (e) {
      audio = { outputs: [], inputs: [], programs: [], error: errorText(e) };
    }
  }

  // Names from a running OBS; typing them works without it.
  let obs = $state.raw({ scenes: [], inputs: [], error: "" });
  let needsObs = $derived(
    action?.id === "obs" || dialModes.some((m) => m.function === "obs_volume"),
  );
  $effect(() => {
    if (needsObs) loadObs();
  });
  async function loadObs() {
    try {
      const [scenes, inputs] = await invoke("obs_lists");
      obs = { scenes, inputs, error: "" };
    } catch (e) {
      obs = { scenes: [], inputs: [], error: errorText(e) };
    }
  }

  function setMode(index, mode) {
    set("modes", action.params.modes.with(index, mode));
  }

  let mascotList = $state.raw([]);
  $effect(() => {
    if (action?.id === "agent" && !mascotList.length) loadMascots();
  });
  function loadMascots() {
    invoke("mascots").then((list) => (mascotList = list || []));
  }
  const mascotName = (name) =>
    name.startsWith("custom:") ? name.slice(7) : t(`agent.mascot.${name || "own"}`);

  // Media sessions that could be followed by a now-playing key or media dial.
  let mediaSources = $state.raw([]);
  let needsMedia = $derived(
    action?.id === "now_playing" ||
      dialModes.some((m) => m.function === "seek" || m.function === "track"),
  );
  $effect(() => {
    if (needsMedia) {
      invoke("media_sources")
        .then((list) => (mediaSources = list || []))
        .catch(() => (mediaSources = []));
    }
  });

  let plugins = $state.raw([]);
  $effect(() => {
    // A list in the window only needs them; a dial or a step never browses.
    if (browsing || action?.id === "plugin") invoke("list_plugins").then((list) => (plugins = list));
  });

  let soundDevices = $state.raw([]);
  $effect(() => {
    if (action?.id === "sound") invoke("sound_devices").then((list) => (soundDevices = list));
  });

  /** A typed number, rounded and kept within its limits. */
  const whole = (event, low, high) =>
    Math.min(high, Math.max(low, Math.round(Number(event.target.value) || 0)));

  function set(name, value) {
    onchange({ ...action, params: { ...action.params, [name]: value } });
  }

  /** A chosen program brings its own picture to an undecorated key. */
  async function setProgram(program, args = action.params.args) {
    const icon = onicon && program ? await invoke("program_icon", { path: program }) : null;
    const next = { ...action, params: { ...action.params, program, args } };
    if (icon) onicon(next, icon);
    else onchange(next);
  }

  // The towns the typed name could mean, so the user sees which one is used.
  let places = $state.raw([]);
  const search = (name) =>
    invoke("find_places", { name, language: t("calendar.language") })
      .then((found) => found || [])
      .catch(() => []);
  $effect(() => {
    const city = action?.id === "weather" ? action.params.city : "";
    let stale = false;
    if (city) search(city).then((found) => stale || (places = found));
    else places = [];
    return () => (stale = true);
  });

  /** A new name takes its largest place until another is chosen. */
  async function chooseCity(city) {
    const found = city ? await search(city) : [];
    onchange({ ...action, params: { ...action.params, city, at: found[0]?.at } });
  }

  // The Start menu, read when a program action is on show.
  let installed = $state.raw([]);
  $effect(() => {
    if (action?.id === "run" && !installed.length) invoke("installed_programs").then((list) => (installed = list || []));
  });

  async function useInstalled(event) {
    const found = installed[event.target.value];
    event.target.value = "";
    if (found) await setProgram(found.program, found.args);
  }

  async function browse(name) {
    const path = await open({ multiple: false, directory: false });
    if (!path) return;
    if (action.id === "run") await setProgram(path);
    else set(name, path);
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
    picking = false;
    query = "";
    if (id !== action?.id) onchange(id ? newAction(id) : undefined);
  }

  /** Lets an entry of the list be dropped straight onto a control. */
  const carry = (data) => ({
    draggable: !nested,
    ondragstart: (e) => e.dataTransfer.setData(ASSIGN, JSON.stringify(data())),
  });

  function capture(event) {
    if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
    event.preventDefault();
    const keys = hotkeyFrom(event);
    if (keys) set("keys", keys);
  }
</script>

<!-- A program from those playing sound; the chosen one stays in the list after it closes. -->
{#snippet programPicker(value, choose)}
  <label>
    {t("fields.programName")}
    <select {value} onchange={(e) => choose(e.target.value)}>
      <option value="">{t("fields.programChoose")}</option>
      <option value={PLAYING_PROGRAM}>{t("fields.programPlaying")}</option>
      {#each audio.programs as program (program)}
        <option value={program}>{programTitle(program)}</option>
      {/each}
      {#if value && value !== PLAYING_PROGRAM && !audio.programs.includes(value.toLowerCase())}
        <option {value}>{t("fields.programClosed", { name: programTitle(value) })}</option>
      {/if}
    </select>
  </label>
{/snippet}

{#if nested}
  <label>
    {t("fields.action")}
    <select value={action.id} onchange={(e) => pick(e.target.value)}>
      {#each choices as [id] (id)}
        <option value={id}>{actionTitle(id)}</option>
      {/each}
    </select>
  </label>
{:else if !browsing}
  <div class="chosen">
    <span class="badge"><Icon name={ACTIONS[action.id]?.icon ?? "ban"} size={20} /></span>
    <div>
      <h4>{actionTitle(action.id)}</h4>
      <p>{t(`actionHint.${action.id}`)}</p>
    </div>
    <button onclick={() => (picking = true)}>{t("fields.change_action")}</button>
  </div>
{:else}
  <input type="search" placeholder={t("fields.search")} aria-label={t("fields.search")} bind:value={query} />
  <div class="catalog">
    {#if action}
      <div class="row">
        <button onclick={() => (picking = false)}>{t("common.cancel")}</button>
        <button onclick={() => pick("")}><Icon name="ban" />{t("fields.none")}</button>
      </div>
    {/if}
    {#each Object.entries(GROUPS) as [group, ids] (group)}
      {@const shown = ids.filter((id) => (!only || only.includes(id)) && matches(`${actionTitle(id)} ${t(`actionHint.${id}`)} ${t(`group.${group}`)}`))}
      {#if shown.length}
        {@const open_ = !!query || !!only || section === group}
        <button class="section" aria-expanded={open_} onclick={() => (section = section === group ? "" : group)}>
          <span>{t(`group.${group}`)}</span>
          {#if !open_}<small>{shown.map(actionTitle).join(", ")}</small>{/if}
        </button>
        {#if open_}
          <div class="list" role="group" aria-label={t(`group.${group}`)}>
            {#each shown as id (id)}
              <button {...carry(() => ({ action: newAction(id) }))} class:on={action?.id === id} aria-pressed={action?.id === id} onclick={() => pick(id)}>
                <Icon name={ACTIONS[id].icon} />
                <span><b>{actionTitle(id)}</b><small>{t(`actionHint.${id}`)}</small></span>
              </button>
            {/each}
            {#if group === "plugins"}
              <!-- Installed plugins' actions, ready to drag like the built-in ones. -->
              {#each plugins as p (p.id)}
                {#each p.actions as a (a.id)}
                  {@const made = () => ({ ...newAction("plugin"), params: { plugin: p.id, action: a.id, values: {} } })}
                  <button {...carry(() => ({ action: made(), title: a.name }))} onclick={() => { query = ""; picking = false; onchange(made()); }}>
                    <Icon name={ACTIONS.plugin.icon} />
                    <span><b>{a.name}</b><small>{p.name}</small></span>
                  </button>
                {/each}
              {/each}
              <p class="hint">{t(plugins.length ? "fields.pluginsMore" : "fields.pluginsNone")}</p>
              <button onclick={() => invoke("open_plugins")}>{t("fields.openPlugins")}</button>
            {/if}
          </div>
        {/if}
      {/if}
    {/each}
    {#if onpreset}
      {@const found = Object.entries(PRESETS)
        .map(([set_, presets]) => [set_, presets.filter(([id]) => matches(`${t(`preset.${id}`)} ${t(`presetSet.${set_}`)}`))])
        .filter(([, presets]) => presets.length)}
      {#if found.length}
        {@const open_ = !!query || section === "ready"}
        <button class="section" aria-expanded={open_} onclick={() => (section = section === "ready" ? "" : "ready")}>
          <span>{t("fields.readyMade")}</span>
          {#if !open_}<small>{found.map(([set_]) => t(`presetSet.${set_}`)).join(", ")}</small>{/if}
        </button>
        {#if open_}
          {#each found as [set_, presets] (set_)}
            <h5>{t(`presetSet.${set_}`)}</h5>
            <div class="tiles">
              {#each presets as preset (preset[0])}
                <button
                  {...carry(() => ({ action: presetAction(preset), icon: `lucide:${preset[1]}`, title: t(`preset.${preset[0]}`) }))}
                  onclick={() => {
                    query = "";
                    picking = false;
                    onpreset({ title: t(`preset.${preset[0]}`), icon: `lucide:${preset[1]}`, action: presetAction(preset) });
                  }}
                >
                  <Icon name={preset[1]} />{t(`preset.${preset[0]}`)}
                </button>
              {/each}
            </div>
          {/each}
        {/if}
      {/if}
    {/if}
  </div>
{/if}

{#if nested || !browsing}
{#if audio.error && needsAudio}<p>{audio.error}</p>{/if}

{#if action?.id === "media" && !nested}
  <p class="hint">
    {t("fields.mediaShows")}
    <button type="button" onclick={() => pick("now_playing")}>{t("fields.mediaShow")}</button>
  </p>
{/if}

{#if action?.id === "hotkey"}
  <label>
    {t("fields.shortcut")}
    <input
      readonly
      placeholder={t("fields.shortcutHint")}
      value={action.params.keys.join(" + ")}
      onkeydown={capture}
    />
  </label>
  <label>
    {t("fields.typeShortcut")}
    <input
      placeholder="meta+d"
      value={action.params.keys.join("+")}
      onchange={(e) => set("keys", e.target.value.split("+").map((k) => k.trim()).filter(Boolean))}
    />
  </label>
{:else if action?.id === "text"}
  <label>
    {t("fields.text")}
    <textarea rows="3" value={action.params.text} onchange={(e) => set("text", e.target.value)}
    ></textarea>
  </label>
{:else if action?.id === "run"}
  {#if installed.length}
    <label>
      {t("fields.installed")}
      <select value="" onchange={useInstalled}>
        <option value="">{t("fields.chooseInstalled")}</option>
        {#each installed as p, i (p.name)}
          <option value={i}>{p.name}</option>
        {/each}
      </select>
    </label>
  {/if}
  <label>
    {t("fields.program")}
    <input
      placeholder="notepad.exe"
      value={action.params.program}
      onchange={(e) => setProgram(e.target.value.replace(/^"(.*)"$/, "$1"))}
    />
  </label>
  <button class="browse" onclick={() => browse("program")}>{t("fields.browse")}</button>
  <label class="check">
    <input type="checkbox" checked={!!action.params.switch} onchange={(e) => set("switch", e.target.checked)} />
    {t("fields.switch")}
  </label>
  <label>
    {t("fields.args")}
    <textarea
      rows="2"
      value={(action.params.args ?? []).join("\n")}
      onchange={(e) => set("args", e.target.value.split("\n").filter(Boolean))}></textarea>
  </label>
{:else if action?.id === "open"}
  <label>
    {t("fields.target")}
    <input
      placeholder="https://…"
      value={action.params.target}
      onchange={(e) => set("target", e.target.value.replace(/^"(.*)"$/, "$1"))}
    />
  </label>
  <button class="browse" onclick={() => browse("target")}>{t("fields.chooseFile")}</button>
{:else if action?.id === "app_volume" || action?.id === "close_program"}
  {#if action.id === "app_volume"}
    <label class="check">
      <input
        type="checkbox"
        checked={action.params.program === ACTIVE_PROGRAM}
        onchange={(e) => set("program", e.target.checked ? ACTIVE_PROGRAM : "")}
      />
      {t("fields.activeProgram")}
    </label>
  {/if}
  {#if action.id === "app_volume"}
    {#if action.params.program !== ACTIVE_PROGRAM}
      {@render programPicker(action.params.program, (v) => set("program", v))}
    {/if}
  {:else}
    <label>
      {t("fields.programName")}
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
  {/if}
  {#if action.id === "app_volume"}
    <label>
      {t("fields.command")}
      <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
        {#each Object.keys(COMMANDS.app_volume) as id (id)}
          <option value={id}>{commandTitle("app_volume", id)}</option>
        {/each}
      </select>
    </label>
    {#if action.params.command !== "mute"}
      <label>
        {t("fields.volumeStep")}
        <select value={action.params.step ?? 1} onchange={(e) => set("step", Number(e.target.value))}>
          {#each [1, 2, 5, 10] as n (n)}
            <option value={n}>{n}%</option>
          {/each}
        </select>
      </label>
    {/if}
    <p>{t("fields.appVolumeHint")}</p>
  {/if}
{:else if action?.id === "audio_output" || action?.id === "audio_input"}
  {@const plugged = action.id === "audio_output" ? audio.outputs : audio.inputs}
  <p>{t(action.id === "audio_output" ? "fields.outputHint" : "fields.inputHint")}</p>
  {#each [...new Set([...plugged, ...action.params.devices])] as name (name)}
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
    {t("fields.address")}
    <input placeholder="https://…" value={action.params.url} onchange={(e) => set("url", e.target.value.trim())} />
  </label>
  <label>
    {t("fields.body")}
    <textarea rows="3" value={action.params.body ?? ""} onchange={(e) => set("body", e.target.value)}></textarea>
  </label>
{:else if action?.id === "toggle"}
  {#each [["first", "fields.firstPress"], ["second", "fields.nextPress"]] as [side, title] (side)}
    <fieldset>
      <legend>{t(title)}</legend>
      <ActionFields action={action.params[side]} {profiles} {folders} nested onchange={(a) => set(side, a)} />
    </fieldset>
  {/each}
{:else if action?.id === "microphone" || action?.id === "mouse" || action?.id === "system"}
  <label>
    {t("fields.command")}
    <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.keys(COMMANDS[action.id]) as id (id)}
        <option value={id}>{commandTitle(action.id, id)}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "obs"}
  {@const command = action.params.command}
  <label>
    {t("fields.command")}
    <select value={command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.keys(COMMANDS.obs) as id (id)}
        <option value={id}>{commandTitle("obs", id)}</option>
      {/each}
    </select>
  </label>
  {#if command === "scene" || command === "mute" || command === "source" || command === "level"}
    {@const names = command === "scene" ? obs.scenes : obs.inputs}
    {@const chosen = action.params.name}
    <label>
      {t(command === "scene" ? "fields.scene" : command === "source" ? "fields.sceneSource" : "fields.source_name")}
      <!-- The sources of a scene are not listed, so their name is typed. -->
      {#if names.length && command !== "source"}
        <select value={chosen} onchange={(e) => set("name", e.target.value)}>
          <option value="">{t("fields.obsChoose")}</option>
          {#each chosen && !names.includes(chosen) ? [chosen, ...names] : names as name (name)}
            <option value={name}>{name}</option>
          {/each}
        </select>
      {:else}
        <input value={chosen} onchange={(e) => set("name", e.target.value)} />
      {/if}
    </label>
    {#if !chosen}<p role="alert">{t("fields.obsUnset")}</p>{/if}
  {/if}
  {#if command === "mute"}
    <label class="check">
      <input type="checkbox" checked={!!action.params.speak} onchange={(e) => set("speak", e.target.checked)} />
      {t("fields.obsSpeak")}
    </label>
  {/if}
  {#if obs.error}<p>{obs.error}</p>{/if}
  <p>{t("fields.obsHint")}</p>
{:else if action?.id === "discord"}
  {@const command = action.params.command}
  <label>
    {t("fields.command")}
    <select value={command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.keys(COMMANDS.discord) as id (id)}
        <option value={id}>{commandTitle("discord", id)}</option>
      {/each}
    </select>
  </label>
  {#if command === "mute"}
    <label class="check">
      <input type="checkbox" checked={!!action.params.speak} onchange={(e) => set("speak", e.target.checked)} />
      {t("fields.discordSpeak")}
    </label>
  {/if}
  {#if command === "member"}
    <p>{t("fields.discordMemberHint")}</p>
  {/if}
  <p>{t("fields.discordHint")}</p>
{:else if action?.id === "sound"}
  <label>
    {t("fields.soundFile")}
    <input value={action.params.path} onchange={(e) => set("path", e.target.value.replace(/^"(.*)"$/, "$1"))} />
  </label>
  <button class="browse" onclick={() => browse("path")}>{t("fields.chooseFile")}</button>
  <label>
    {t("fields.soundDevice")}
    <select value={action.params.device} onchange={(e) => set("device", e.target.value)}>
      <option value="">{t("fields.defaultDevice")}</option>
      {#each [...new Set([...soundDevices, action.params.device].filter(Boolean))] as name (name)}
        <option value={name}>{name}</option>
      {/each}
    </select>
  </label>
  <p>{t("fields.soundHint")}</p>
{:else if action?.id === "home_assistant"}
  <label>
    {t("fields.service")}
    <input placeholder="light.toggle" value={action.params.service} onchange={(e) => set("service", e.target.value.trim())} />
  </label>
  <label>
    {t("fields.entity")}
    <input placeholder="light.desk" value={action.params.entity} onchange={(e) => set("entity", e.target.value.trim())} />
  </label>
  <p>{t("fields.homeHint")}</p>
{:else if action?.id === "plugin"}
  {@const plugin = plugins.find((p) => p.id === action.params.plugin)}
  {@const chosen = plugin?.actions.find((a) => a.id === action.params.action)}
  <label>
    {t("fields.pluginAction")}
    <select
      value={chosen ? `${plugin.id}/${chosen.id}` : ""}
      onchange={(e) => {
        const [plugin, id] = e.target.value.split("/");
        onchange({ ...action, params: { plugin, action: id ?? "", values: {} } });
      }}
    >
      <option value="">{t("fields.choosePlugin")}</option>
      {#each plugins as p (p.id)}
        <optgroup label={p.name}>
          {#each p.actions as a (a.id)}
            <option value="{p.id}/{a.id}">{a.name}</option>
          {/each}
        </optgroup>
      {/each}
    </select>
  </label>
  {#each chosen?.fields ?? [] as field (field.id)}
    <label>
      {field.label}
      <input
        value={action.params.values?.[field.id] ?? ""}
        onchange={(e) => set("values", { ...action.params.values, [field.id]: e.target.value })}
      />
    </label>
  {/each}
  <p>{t("fields.pluginHint")}</p>
  <button onclick={() => invoke("open_plugins")}>{t("fields.openPlugins")}</button>
{:else if action?.id === "clock"}
  <label class="check">
    <input type="checkbox" checked={action.params.seconds} onchange={(e) => set("seconds", e.target.checked)} />
    {t("fields.seconds")}
  </label>
  <label class="check">
    <input type="checkbox" checked={!!action.params.date} onchange={(e) => set("date", e.target.checked)} />
    {t("fields.date")}
  </label>
  {#if action.params.date}
    <label class="check">
      <input type="checkbox" checked={!action.params.no_occasions} onchange={(e) => set("no_occasions", !e.target.checked)} />
      {t("fields.occasions")}
    </label>
  {/if}
  <details>
  <summary>{t("fields.zone")}{action.params.zone ? `: ${action.params.zone}` : ""}</summary>
  <label>
    {t("fields.zone")}
    <select value={action.params.zone ?? ""} onchange={(e) => set("zone", e.target.value || undefined)}>
      <option value="">{t("fields.zoneOwn")}</option>
      {#each ZONES as zone (zone)}
        <option value={zone}>{zone.replaceAll("_", " ")}</option>
      {/each}
    </select>
  </label>
  </details>
{:else if action?.id === "timer"}
  <label>
    {t("fields.minutes")}
    <input
      type="number"
      min="0"
      max="1440"
      value={action.params.minutes}
      onchange={(e) => set("minutes", whole(e, 0, 1440))}
    />
  </label>
  <label>
    {t("fields.timerSeconds")}
    <input type="number" min="0" max="59" value={action.params.seconds ?? 0} onchange={(e) => set("seconds", whole(e, 0, 59))} />
  </label>
  <label>
    {t("fields.rest")}
    <input type="number" min="0" max="240" value={action.params.rest ?? 0} onchange={(e) => set("rest", whole(e, 0, 240))} />
  </label>
  <label>
    {t("fields.timerSound")}
    <input value={action.params.sound ?? ""} onchange={(e) => set("sound", e.target.value.replace(/^"(.*)"$/, "$1") || undefined)} />
  </label>
  <button class="browse" onclick={() => browse("sound")}>{t("fields.chooseFile")}</button>
  <p>{t("fields.timerHint")}</p>
{:else if action?.id === "monitor"}
  <label>
    {t("fields.source")}
    <select value={action.params.source} onchange={(e) => set("source", e.target.value)}>
      {#each STATS as id (id)}
        <option value={id}>{commandTitle("monitor", id)}</option>
      {/each}
    </select>
  </label>
  {#each ["warn", "alarm"] as level (level)}
    <label>
      {t(["battery", "disk_free"].includes(action.params.source) ? `fields.${level}Below` : `fields.${level}Above`)}
      <input
        type="number"
        min="0"
        value={action.params[level] ?? ""}
        onchange={(e) => set(level, e.target.value === "" ? undefined : whole(e, 0, 1000000))}
      />
    </label>
  {/each}
  {#if action.params.source === "cpu_temp"}<p>{t("fields.cpuTempHint")}</p>{/if}
{:else if action?.id === "weather"}
  <label>
    {t("fields.city")}
    <input value={action.params.city} onchange={(e) => chooseCity(e.target.value.trim())} />
  </label>
  {#if places.length}
    <label>
      {t("fields.place")}
      <select value={action.params.at ?? places[0].at} onchange={(e) => set("at", e.target.value)}>
        {#each places as p (p.at)}
          <option value={p.at}>{[p.name, p.region, p.country].filter(Boolean).join(", ")}</option>
        {/each}
      </select>
    </label>
  {/if}
  <p>{t("fields.weatherHint")}</p>
{:else if action?.id === "agent"}
  <label>
    {t("fields.agentTool")}
    <select value={{ claude_app: "claude", chatgpt: "codex" }[action.params?.tool] ?? action.params?.tool ?? "claude"} onchange={(e) => set("tool", e.target.value)}>
      {#each ["claude", "codex", "antigravity", "opencode"] as tool (tool)}
        <option value={tool}>{t(`agent.tool.${tool}`)}</option>
      {/each}
    </select>
  </label>
  <label>
    {t("fields.agentView")}
    <select value={action.params?.view ?? ""} onchange={(e) => set("view", e.target.value)}>
      <option value="">{t("fields.agentViewMascot")}</option>
      <option value="usage">{t("fields.agentViewUsage")}</option>
    </select>
  </label>
  <label>
    {t("fields.agentCount")}
    <select value={action.params?.count ?? ""} onchange={(e) => set("count", e.target.value)}>
      <option value="">{t("fields.agentCountLeft")}</option>
      <option value="used">{t("fields.agentCountUsed")}</option>
    </select>
  </label>
  {#if action.params?.view !== "usage"}
    <div class="mascots" role="group" aria-label={t("fields.agentMascot")}>
      {#each [["", null], ...mascotList, ["none", null]] as [name, picture] (name)}
        <button
          type="button"
          class:chosen={(action.params?.mascot ?? "") === name}
          aria-pressed={(action.params?.mascot ?? "") === name}
          title={mascotName(name)}
          onclick={() => set("mascot", name)}
        >
          {#if picture}<img src={picture} alt={mascotName(name)} />{:else}{mascotName(name)}{/if}
        </button>
      {/each}
    </div>
    <p class="hint">{t("fields.agentOwn")}</p>
    <div class="mascot-tools">
      <button type="button" onclick={() => invoke("open_mascots")}>{t("fields.agentFolder")}</button>
      <button type="button" onclick={loadMascots}>{t("fields.agentReload")}</button>
    </div>
    <label class="check">
      <input
        type="checkbox"
        checked={action.params?.still !== true}
        onchange={(e) => set("still", !e.target.checked)}
      />
      {t("fields.agentAnimate")}
    </label>
    <label>
      {t("fields.agentSleep")}
      <select value={action.params.sleep ?? 5} onchange={(e) => set("sleep", Number(e.target.value))}>
        {#each [1, 5, 15, 60] as n (n)}
          <option value={n}>{t("summary.minutes", { n })}</option>
        {/each}
        <option value={0}>{t("fields.agentNeverSleeps")}</option>
      </select>
    </label>
  {/if}
  {#if action.params?.tool === "antigravity"}
    <label>
      {t("fields.agentPool")}
      <select value={action.params?.pool ?? ""} onchange={(e) => set("pool", e.target.value)}>
        <option value="">Gemini</option>
        <option value="3p">Claude / GPT</option>
      </select>
    </label>
  {/if}
  <p>{t("fields.agentHint")}</p>
{:else if action?.id === "now_playing"}
  <label>
    {t("fields.nowPlayingSource")}
    <select value={action.params?.source ?? ""} onchange={(e) => set("source", e.target.value)}>
      <option value="">{t("fields.nowPlayingSourceAuto")}</option>
      {#each mediaSources as s (s.source)}
        <option value={s.source}>
          {s.name}{s.title ? ` — ${s.title}` : ""}{s.playing ? " ♪" : ""}
        </option>
      {/each}
      {#if action.params?.source && !mediaSources.some((s) => s.source === action.params.source)}
        <option value={action.params.source}>{action.params.source}</option>
      {/if}
    </select>
  </label>
  {#if action.params?.source}
    {@const known = mediaSources.find((s) => s.source === action.params.source)}
    <p>{t("fields.knobForSource", { name: known?.name ?? action.params.source })}</p>
  {/if}
  {#if strip}
    <label class="check">
      <input
        type="checkbox"
        checked={action.params?.swipe_track === true}
        onchange={(e) => set("swipe_track", e.target.checked)}
      />
      {t("fields.nowPlayingSwipeTrack")}
    </label>
    {#if action.params?.swipe_track === true}
      <p>{t("fields.nowPlayingSwipeHint")}</p>
    {/if}
  {/if}
  <p>{t("fields.nowPlayingHint")}</p>
{:else if action?.id === "status"}
  <label>
    {t("fields.address")}
    <input placeholder="https://…" value={action.params.url} onchange={(e) => set("url", e.target.value.trim())} />
  </label>
  <p>{t("fields.statusHint")}</p>
{:else if action?.id === "value"}
  <label>
    {t("fields.address")}
    <input placeholder="https://…" value={action.params.url} onchange={(e) => set("url", e.target.value.trim())} />
  </label>
  <label>
    {t("fields.path")}
    <input placeholder="data.0.price" value={action.params.path} onchange={(e) => set("path", e.target.value.trim())} />
  </label>
  <label>
    {t("fields.unit")}
    <input value={action.params.unit ?? ""} onchange={(e) => set("unit", e.target.value)} />
  </label>
  <label>
    {t("fields.every")}
    <input type="number" min="5" value={action.params.every} onchange={(e) => set("every", whole(e, 5, 86400))} />
  </label>
{:else if action?.id === "command"}
  <label>
    {t("fields.program")}
    <input
      placeholder="powershell"
      value={action.params.program}
      onchange={(e) => set("program", e.target.value.replace(/^"(.*)"$/, "$1"))}
    />
  </label>
  <label>
    {t("fields.args")}
    <textarea
      rows="3"
      value={(action.params.args ?? []).join("\n")}
      onchange={(e) => set("args", e.target.value.split("\n").filter(Boolean))}></textarea>
  </label>
  <label>
    {t("fields.every")}
    <input type="number" min="2" value={action.params.every} onchange={(e) => set("every", whole(e, 2, 86400))} />
  </label>
  <p>{t("fields.commandHint")}</p>
{:else if action?.id === "counter"}
  <p>{t("fields.counterHint")}</p>
{:else if action?.id === "page"}
  <label>
    {t("fields.turn")}
    <select value={String(action.params.step)} onchange={(e) => set("step", Number(e.target.value))}>
      <option value="1">{t("fields.nextPage")}</option>
      <option value="-1">{t("fields.previousPage")}</option>
    </select>
  </label>
{:else if action?.id === "brightness"}
  <label>
    {t("fields.change")}
    <select value={String(action.params.step)} onchange={(e) => set("step", Number(e.target.value))}>
      <option value="10">{t("fields.brighter")}</option>
      <option value="-10">{t("fields.dimmer")}</option>
    </select>
  </label>
{:else if action?.id === "wait"}
  <label>
    {t("fields.milliseconds")}
    <input
      type="number"
      min="0"
      value={action.params.ms}
      onchange={(e) => set("ms", Math.max(0, Math.round(Number(e.target.value) || 0)))}
    />
  </label>
{:else if action?.id === "dial"}
  {#each action.params.modes as mode, i (i)}
    <fieldset class="dial-mode">
      <legend>{t("fields.dialMode", { n: i + 1 })}</legend>
      <label>
        {t("fields.dialFunction")}
        <select value={mode.function} onchange={(e) => setMode(i, newDialMode(e.target.value))}>
          {#each Object.entries(DIAL_GROUPS) as [group, ids] (group)}
            <optgroup label={t(`dialGroup.${group}`)}>
              {#each ids as id (id)}
                <option value={id}>{t(`dial.${id}`)}</option>
              {/each}
            </optgroup>
          {/each}
        </select>
      </label>
      {#if mode.function === "app_volume"}
        {@render programPicker(mode.program ?? "", (v) => setMode(i, { ...mode, program: v }))}
      {:else if mode.function === "obs_volume"}
        <label>
          {t("fields.source_name")}
          <input
            list="dial-obs-inputs"
            value={mode.input ?? ""}
            onchange={(e) => setMode(i, { ...mode, input: e.target.value })}
          />
        </label>
        <datalist id="dial-obs-inputs">
          {#each obs.inputs as name (name)}
            <option value={name}></option>
          {/each}
        </datalist>
      {:else if mode.function === "discord_member_volume"}
        <label>
          {t("fields.discordSlot")}
          <input
            type="number"
            min="1"
            max="16"
            value={(mode.slot ?? 0) + 1}
            onchange={(e) => setMode(i, { ...mode, slot: whole(e, 1, 16) - 1 })}
          />
        </label>
      {:else if mode.function === "shortcuts"}
        <div class="pair">
          <label>
            {t("fields.dialLeft")}
            <input
              placeholder="ctrl+z"
              value={shortcutText(mode.left)}
              onchange={(e) => setMode(i, { ...mode, left: parseShortcut(e.target.value) })}
            />
          </label>
          <label>
            {t("fields.dialRight")}
            <input
              placeholder="ctrl+y"
              value={shortcutText(mode.right)}
              onchange={(e) => setMode(i, { ...mode, right: parseShortcut(e.target.value) })}
            />
          </label>
        </div>
      {:else if mode.function === "seek" || mode.function === "track"}
        <label>
          {t("fields.dialSource")}
          <select value={mode.source ?? ""} onchange={(e) => setMode(i, { ...mode, source: e.target.value })}>
            <option value="">{t("fields.nowPlayingSourceAuto")}</option>
            {#each mediaSources as s (s.source)}
              <option value={s.source}>
                {s.name}{s.title ? ` — ${s.title}` : ""}{s.playing ? " ♪" : ""}
              </option>
            {/each}
            {#if mode.source && !mediaSources.some((s) => s.source === mode.source)}
              <option value={mode.source}>{mode.source}</option>
            {/if}
          </select>
        </label>
      {/if}
      {#if DIAL_STEPS[mode.function] !== undefined}
        <div class="pair">
          <label>
            {t("fields.dialStep")}
            <input
              type="number"
              min="0"
              value={mode.step ?? 0}
              placeholder={String(DIAL_STEPS[mode.function])}
              onchange={(e) =>
                setMode(i, { ...mode, step: Math.max(0, Math.round(Number(e.target.value) || 0)) })}
            />
          </label>
          <label class="check">
            <input
              type="checkbox"
              checked={mode.accel !== false}
              onchange={(e) => setMode(i, { ...mode, accel: e.target.checked })}
            />
            {t("fields.dialAccel")}
          </label>
        </div>
      {/if}
      {#if action.params.modes.length > 1}
        <button onclick={() => set("modes", action.params.modes.toSpliced(i, 1))}>
          {t("fields.dialRemove")}
        </button>
      {/if}
    </fieldset>
  {/each}
  <button onclick={() => set("modes", [...action.params.modes, newDialMode("volume")])}>
    {t("fields.dialAdd")}
  </button>
  <label class="check">
    <input
      type="checkbox"
      checked={!!action.params.press}
      onchange={(e) => set("press", e.target.checked ? newAction("microphone") : null)}
    />
    {t("fields.dialPress")}
  </label>
  {#if action.params.press}
    <ActionFields
      action={action.params.press}
      {profiles}
      {folders}
      nested
      onchange={(a) => set("press", a)}
    />
  {:else}
    <p>{t("fields.dialPressHint")}</p>
  {/if}
  <p>{t("fields.dialHint")}</p>
{:else if action?.id === "media"}
  <label>
    {t("fields.command")}
    <select value={action.params.command} onchange={(e) => set("command", e.target.value)}>
      {#each Object.keys(MEDIA) as id (id)}
        <option value={id}>{commandTitle("media", id)}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "switch_profile"}
  <label>
    {t("fields.switchTo")}
    <select value={action.params.profile} onchange={(e) => set("profile", e.target.value)}>
      <option value="">{t("fields.chooseProfile")}</option>
      {#each Object.entries(profiles) as [id, profile] (id)}
        <option value={id}>{profile.name}</option>
      {/each}
    </select>
  </label>
{:else if action?.id === "open_folder"}
  <label>
    {t("fields.folder")}
    <select value={action.params.folder} onchange={(e) => set("folder", e.target.value)}>
      <option value="">{t("fields.chooseFolder")}</option>
      {#each folders as folder (folder)}
        <option value={folder}>{folder}</option>
      {/each}
    </select>
  </label>
  {#if onnewfolder}
    <button onclick={onnewfolder}>{t("fields.newFolder")}</button>
  {/if}
{:else if action?.id === "sequence"}
  <label>
    {t("fields.delay")}
    <input
      type="number"
      min="0"
      value={action.params.delay_ms}
      onchange={(e) => set("delay_ms", Math.max(0, Math.round(Number(e.target.value) || 0)))}
    />
  </label>
  <p>{t("fields.sequenceTime", { s: sequenceSeconds(action.params) })}</p>
  {#each action.params.steps as step, i (i)}
    <fieldset>
      <legend>{t("fields.step", { n: i + 1 })}</legend>
      <ActionFields
        action={step}
        {profiles}
        {folders}
        nested
        onchange={(next) => set("steps", action.params.steps.with(i, next))}
      />
      <button aria-label={t("fields.stepUp")} disabled={i === 0} onclick={() => swapSteps(i, i - 1)}>↑</button>
      <button
        aria-label={t("fields.stepDown")}
        disabled={i === action.params.steps.length - 1}
        onclick={() => swapSteps(i, i + 1)}>↓</button>
      <button onclick={() => set("steps", action.params.steps.toSpliced(i, 1))}>{t("fields.removeStep")}</button>
    </fieldset>
  {/each}
  <button onclick={() => set("steps", [...action.params.steps, newAction("hotkey")])}>
    {t("fields.addStep")}
  </button>
{/if}
{/if}

<style>
  .mascots {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(56px, 1fr));
    gap: 4px;
  }
  .mascots button {
    min-height: 56px;
    padding: 2px;
    font-size: 11px;
    overflow: hidden;
    background: #000;
    color: #fff;
  }
  .mascots button.chosen {
    outline: 2px solid var(--accent, #38bdf8);
  }
  .mascot-tools {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .mascot-tools button {
    width: auto;
  }
  .mascots img {
    width: 52px;
    height: 52px;
  }
  input[type="search"] {
    width: 100%;
    box-sizing: border-box;
  }
  .catalog {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    margin: 0.5rem 0 1rem;
  }
  .row {
    display: flex;
    gap: 0.35rem;
  }
  .row button {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }
  .section {
    display: flex;
    flex-direction: column;
    font-weight: 600;
    text-align: left;
  }
  .section small {
    width: 100%;
    font-weight: 400;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  h5 {
    margin: 0.4rem 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .section[aria-expanded="true"] {
    border-color: var(--accent);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 0 0.4rem;
  }
  .list button {
    display: flex;
    align-items: center;
    gap: 0.7rem;
    padding-block: 0.25rem;
    border-color: transparent;
    background: transparent;
    text-align: left;
  }
  .list button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .list span {
    display: flex;
    flex-direction: column;
  }
  b {
    font-weight: 500;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .chosen {
    display: grid;
    grid-template-columns: auto 1fr auto;
    gap: 0.65rem;
    align-items: start;
    margin-bottom: 0.9rem;
    padding-bottom: 0.8rem;
    border-bottom: 1px solid var(--line);
  }
  .badge {
    display: grid;
    place-items: center;
    width: 2.4rem;
    height: 2.4rem;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .chosen h4 {
    margin: 0;
    font-size: 14px;
  }
  .chosen p {
    margin: 0.15rem 0 0;
    font-size: 12px;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 0.35rem;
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
  summary {
    cursor: pointer;
    color: var(--muted);
    margin-bottom: 0.5rem;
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
