<script lang="ts">
  type Monogram = { letter: string; colors: string }

  let { icon, small = false }: { icon: Monogram; small?: boolean } = $props()
</script>

<span
  aria-hidden="true"
  class={[
    'grid shrink-0 place-items-center font-bold leading-none',
    small ? 'size-6 rounded-tooltip text-sm' : 'size-8 rounded-item text-lg',
    icon.colors,
  ]}
>
  {icon.letter}
</span>
