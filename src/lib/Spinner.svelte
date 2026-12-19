<script lang="ts">
  let { size = 18 }: { size?: number } = $props();
</script>

<span class="spinner" style:width="{size}px" style:height="{size}px" role="status" aria-label="Loading"></span>

<style>
  .spinner { flex: none; display: inline-block; border-radius: 50%; border: 2px solid var(--line-strong); border-top-color: var(--bone); animation: spin 0.8s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  @media (prefers-reduced-motion: reduce) { .spinner { animation-duration: 2.4s; } }
</style>
