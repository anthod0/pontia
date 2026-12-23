<script lang="ts">
  import StripeForm from './StripeForm.svelte'
  import ShopifyForm from './ShopifyForm.svelte'
  import SentryForm from './SentryForm.svelte'
  import PaddleForm from './PaddleForm.svelte'
  import RssForm from './RssForm.svelte'
  import PathWatchForm from './PathWatchForm.svelte'
  import LoadForm from './LoadForm.svelte'
  import WebhookForm from './WebhookForm.svelte'
  import LinearForm from './LinearForm.svelte'
  import GithubForm from './GithubForm.svelte'
  import XStreamForm from './XStreamForm.svelte'
  import type { Trigger } from '../../api/triggers'
  import type { Kind } from './catalog'
  import type { githubReturn } from './github'
  let {
    row,
    kind,
    returned,
    origin,
  }: {
    origin?: App.PageState['triggerOrigin']
    returned?: ReturnType<typeof githubReturn>
    row?: Trigger
    kind?: Kind
  } = $props()
  const forms = {
    rss: RssForm,
    path_watch: PathWatchForm,
    system_load: LoadForm,
    webhook: WebhookForm,
    paddle: PaddleForm,
    shopify: ShopifyForm,
    sentry: SentryForm,
    stripe: StripeForm,
    github: GithubForm,
    linear: LinearForm,
    x_stream: XStreamForm,
  } satisfies Record<Kind, unknown>
  const Form = $derived(forms[row?.source_kind ?? kind!])
</script>

<Form {row} {origin} {returned} />
