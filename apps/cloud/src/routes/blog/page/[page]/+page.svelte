<script lang="ts">
  import BlogListing from "$lib/components/BlogListing.svelte";
  import type { PageProps } from "./$types";

  let { data }: PageProps = $props();
</script>

{#key data.page}
  <BlogListing {data} />
{/key}
