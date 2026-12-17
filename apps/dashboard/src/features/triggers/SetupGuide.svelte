<script lang="ts">
  type Step = { text: string; link?: { href: string; label: string } }
  let { steps }: { steps: Step[] } = $props()
</script>

<ol class="grid gap-2.5 rounded-item bg-muted/60 p-3 text-13 leading-5">
  {#each steps as step, index}
    <li class="flex gap-2.5">
      <span aria-hidden="true" class="grid size-5 shrink-0 place-items-center rounded-full bg-surface text-xs font-semibold text-heading">{index + 1}</span>
      <div>
        {#if step.link}
          <a class="font-medium text-primary hover:underline" href={step.link.href} target="_blank" rel="noopener noreferrer">{step.link.label} <span aria-hidden="true">↗</span></a>
        {/if}
        {step.text}
      </div>
    </li>
  {/each}
</ol>
