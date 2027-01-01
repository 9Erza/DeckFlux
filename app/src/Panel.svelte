<script>
  // The deck on the screen. It only shows pictures and reports presses.
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";

  const KEYS = 15;
  let images = $state.raw({});

  const refresh = () => invoke("panel_images").then((next) => (images = next));

  onMount(() => {
    refresh();
    const unlisten = listen("panel-changed", refresh);
    return () => unlisten.then((stop) => stop());
  });

  let down = null;

  function press(event, key) {
    if (event.button !== 0) return;
    // The release comes here even if the pointer leaves the key.
    event.currentTarget.setPointerCapture(event.pointerId);
    down = key;
    invoke("panel_press", { key, pressed: true });
  }

  function release() {
    if (down === null) return;
    invoke("panel_press", { key: down, pressed: false });
    down = null;
  }
</script>

<svelte:window oncontextmenu={(e) => e.preventDefault()} />

<div class="panel">
  {#each { length: KEYS } as _, key (key)}
    <button
      aria-label={String(key + 1)}
      onpointerdown={(e) => press(e, key)}
      onpointerup={release}
      onpointercancel={release}
    >
      {#if images[`key:${key}`]}
        <img src={images[`key:${key}`]} alt="" draggable="false" />
      {/if}
    </button>
  {/each}
</div>

<style>
  .panel {
    position: fixed;
    inset: 0;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    grid-template-rows: repeat(3, minmax(0, 1fr));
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
