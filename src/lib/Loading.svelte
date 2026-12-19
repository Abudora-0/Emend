<script lang="ts">
  import Spinner from "./Spinner.svelte";

  let { title, hint = "" }: { title: string; hint?: string } = $props();
</script>

<div class="loading" role="status">
  <Spinner size={22} />
  <div>
    <div class="t">{title}</div>
    {#if hint}<div class="s">{hint}</div>{/if}
  </div>
</div>

<style>
  .loading { margin: auto; display: flex; align-items: center; gap: 14px; padding: 24px; }
  .t { font-size: 14px; font-weight: 600; }
  .s { margin-top: 2px; font-size: 12.5px; color: var(--muted); }
</style>
