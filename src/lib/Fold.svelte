<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, open = false, children }: { title: string; open?: boolean; children: Snippet } = $props();
</script>

<details class="fold" {open}>
  <summary>
    <svg viewBox="0 0 20 20" width="14" height="14" aria-hidden="true"><path d="M7 4l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" /></svg>
    {title}
  </summary>
  <div class="inner">{@render children()}</div>
</details>

<style>
  .fold { border: 1px solid var(--line); border-radius: 12px; background: var(--card); }
  summary { display: flex; align-items: center; gap: 8px; padding: 12px 16px; font-size: 13px; font-weight: 600; color: var(--text-soft); cursor: pointer; list-style: none; }
  summary::-webkit-details-marker { display: none; }
  summary:hover { color: var(--text); }
  summary svg { transition: transform 0.12s; color: var(--muted); }
  .fold[open] summary svg { transform: rotate(90deg); }
  .inner { padding: 0 16px 14px 38px; font-size: 13px; line-height: 1.55; color: var(--text-soft); }
  .inner :global(p) { margin: 0 0 8px; }
  .inner :global(ol), .inner :global(ul) { margin: 0; padding-left: 18px; }
</style>
