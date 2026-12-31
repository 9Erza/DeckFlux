<script>
  import { ICONS } from "./icons.js";

  let { name, size = 18 } = $props();
</script>

<span class="icon" style:--size="{size}px" aria-hidden="true">{@html ICONS[name] ?? ""}</span>

<style>
  .icon {
    display: inline-flex;
    flex: none;
  }
  .icon :global(svg) {
    width: var(--size);
    height: var(--size);
  }
</style>
