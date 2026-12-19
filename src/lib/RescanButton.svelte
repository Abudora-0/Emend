<script lang="ts">
  let { busy = false, onclick, label = "Rescan" }: { busy?: boolean; onclick: () => void; label?: string } = $props();
</script>

<button class="btn small" {onclick} disabled={busy} aria-busy={busy}>
  <svg class:spin={busy} viewBox="0 0 20 20" width="14" height="14" aria-hidden="true">
    <path d="M16.5 10a6.5 6.5 0 1 1-1.9-4.6M16.5 3.5v3.3h-3.3" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" />
  </svg>
  {busy ? "Scanning" : label}
</button>

<style>
  .spin { animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spin { animation-duration: 2.4s; } }
</style>
