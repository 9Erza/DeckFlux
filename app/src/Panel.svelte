<script>
  // The deck on the screen. It only shows pictures and reports presses.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  let view = $state.raw({ keys: 0, columns: 1, images: {} });

  const refresh = () => invoke("panel_view").then((next) => (view = next));

  onMount(() => {
    refresh();
    const unlisten = listen("panel-changed", ({ payload }) => {
      if (!payload?.images) return void refresh();
      const base = view.keys === payload.keys ? view.images : {};
      view = { keys: payload.keys, columns: payload.columns, images: { ...base, ...payload.images } };
    });
    return () => unlisten.then((stop) => stop());
  });

  const down = new Map();

  function press(event, key) {
    if (event.button !== 0 || down.has(event.pointerId)) return;
    // The release comes here even if the pointer leaves the key.
    event.currentTarget.setPointerCapture(event.pointerId);
    down.set(event.pointerId, key);
    invoke("panel_press", { key, pressed: true });
  }

  function release(event) {
    const key = down.get(event.pointerId);
    if (key === undefined) return;
    down.delete(event.pointerId);
    invoke("panel_press", { key, pressed: false });
  }
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} />

<div class="panel" style:--columns={view.columns} style:--rows={view.keys / view.columns}>
  {#each { length: view.keys } as _, key (key)}
    <button
      aria-label={String(key + 1)}
      onpointerdown={(e) => press(e, key)}
      onpointerup={release}
      onpointercancel={release}
    >
      {#if view.images[`key:${key}`]}
        <img src={view.images[`key:${key}`]} alt="" draggable="false" />
      {/if}
    </button>
  {/each}
</div>

<style>
  .panel {
    position: fixed;
    inset: 0;
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, 1fr));
    grid-template-rows: repeat(var(--rows), minmax(0, 1fr));
    gap: 8px;
    padding: 10px;
    background: #0b0d12;
    user-select: none;
  }
  button {
    min-width: 0;
    min-height: 0;
    padding: 0;
    border: 1px solid #232836;
    border-radius: 12px;
    background: #000;
    overflow: hidden;
    display: grid;
    place-items: center;
  }
  button:hover {
    border-color: #3b4256;
  }
  button:active {
    transform: scale(0.95);
    border-color: #4cc2ff;
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
</style>
