<script lang="ts">
  let { size = 17 }: { size?: number } = $props();
</script>

<div class="mark" style:font-size="{size}px" aria-label="Emend">
  <span aria-hidden="true">EM</span><span class="struck" aria-hidden="true"
    ><span>M</span><span class="strike" style:height="{(size * 0.141).toFixed(2)}px"></span></span
  ><span aria-hidden="true">END</span>
</div>

<style>
  .mark { display: flex; align-items: center; font-family: var(--wordmark); font-weight: 600; letter-spacing: 0.12em; color: #f4f6ff; line-height: 1; }
  .struck { position: relative; color: #6b7396; }
  .strike { position: absolute; left: -2px; right: -2px; top: 50%; background: var(--butter); transform: rotate(-8deg); }
</style>
