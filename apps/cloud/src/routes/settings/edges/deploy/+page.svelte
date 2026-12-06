<script lang="ts">
  import * as Collapsible from "$lib/components/ui/collapsible";
  import { isValidEdgeHostname } from "@pontia/remote-access-core/edgeEndpoint";
  import { Alert } from "$lib/components/ui/alert";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { ParaglideMessage } from "@inlang/paraglide-js-svelte";
  import { addCodeCopyButtons } from "$lib/code-copy";
  import "$lib/styles/article.css";
  import { m } from "$lib/paraglide/messages";
  import { getLocale, localizeHref } from "$lib/paraglide/runtime";
  import type { ActionData } from "./$types";

  let { form }: { form: ActionData } = $props();
  const invalidField = $derived(form && "field" in form ? form.field : undefined);
  let hostname = $derived(form && "hostname" in form && typeof form.hostname === "string" ? form.hostname : "");
  let existingCertificate = $derived(Boolean(form && "customTls" in form && form.customTls));
  let wildcardPreview = $derived(Boolean(form && "customPreview" in form && form.customPreview));
  const domain = $derived(isValidEdgeHostname(hostname.trim().toLowerCase()));
  const customTls = $derived(domain && existingCertificate);
</script>

<svelte:head>
  <title>{m.deploy_title()}</title>
  <meta name="robots" content="noindex" />
</svelte:head>

<h1>{m.edges_deploy_heading()}</h1>

{#if form?.deployment}
  <section aria-labelledby="deployment-hostname">
    <h2 id="deployment-hostname">{form.deployment.endpoint}</h2>
    <p>{m.deploy_run()}</p>
    <p>{m.deploy_expires({ time: new Date(form.deployment.expiresAt).toLocaleString(getLocale()) })}</p>
    <div class="article-content" {@attach addCodeCopyButtons}>
      <pre><code>{form.deployment.command}</code></pre>
    </div>

    <div class="retry-help">
      <h3>{m.deploy_retry_heading()}</h3>
      <p>{m.deploy_retry_text()}</p>
      <div class="article-content" {@attach addCodeCopyButtons}>
        <pre><code>sudo pontia-edge retry</code></pre>
      </div>
    </div>
    <p class="another-link"><a class="content-link" href={localizeHref("/settings/edges/deploy")}>{m.deploy_another()}</a></p>
  </section>
{:else}
  <p class="intro">{m.edges_deploy_text()}</p>
  <ul class="requirements">
    <li>{m.deploy_dns_requirement()}</li>
    {#if !customTls}
      <li>{m.deploy_port_requirement()}</li>
    {/if}
    <li>{m.deploy_https_requirement()}</li>
  </ul>

  <form class="deployment-form" method="POST">
    <label for="edge-hostname">{m.deploy_hostname_label()}</label>
    <div class="deployment-field">
      <Input
        id="edge-hostname"
        name="hostname"
        type="text"
        inputmode="url"
        autocomplete="off"
        autocapitalize="none"
        spellcheck={false}
        placeholder="edge.example.com or 1.2.3.4"
        maxlength={253}
        bind:value={hostname}
        aria-invalid={invalidField === "hostname" ? true : undefined}
        aria-describedby={invalidField === "hostname" ? "deployment-error" : undefined}
        required
      />
    </div>
    <label for="edge-port">{m.deploy_port_label()}</label>
    <div class="deployment-field">
      <Input
        id="edge-port"
        name="port"
        type="text"
        inputmode="numeric"
        placeholder="8443"
        value={form && "port" in form ? form.port : "443"}
        aria-invalid={invalidField === "port" ? true : undefined}
        aria-describedby={invalidField === "port" ? "deployment-error" : undefined}
      />
    </div>
    {#if domain}
      <Collapsible.Root bind:open={existingCertificate} class="deployment-field">
        <Collapsible.Trigger type="button" class="content-link">{m.deploy_existing_certificate()}</Collapsible.Trigger>
        <Collapsible.Content>
          {#if existingCertificate}
            <label for="tls-cert-path">{m.deploy_tls_cert_path()}</label>
            <Input id="tls-cert-path" name="tls_cert_path" placeholder="/etc/tls/fullchain.pem" value={form && "certPath" in form ? form.certPath : ""} required />
            <label for="tls-key-path">{m.deploy_tls_key_path()}</label>
            <Input id="tls-key-path" name="tls_key_path" placeholder="/etc/tls/privkey.pem" value={form && "keyPath" in form ? form.keyPath : ""} required />
          {/if}
        </Collapsible.Content>
      </Collapsible.Root>
      <Collapsible.Root bind:open={wildcardPreview} class="deployment-field">
        <Collapsible.Trigger type="button" class="content-link">{m.deploy_wildcard_previews()}</Collapsible.Trigger>
        <Collapsible.Content>
          {#if wildcardPreview}
            <label for="preview-base">{m.deploy_preview_base()}</label>
            <Input id="preview-base" aria-describedby="preview-domain-help" name="preview_base_hostname" placeholder="preview.example.com" value={form && "previewBase" in form ? form.previewBase : ""} required />
            <p id="preview-domain-help" class="preview-help">{m.deploy_preview_domain_help()}</p>
            <label for="preview-cert">{m.deploy_tls_cert_path()}</label>
            <Input id="preview-cert" name="preview_tls_cert_path" placeholder="/etc/tls/wildcard.pem" value={form && "previewCertPath" in form ? form.previewCertPath : ""} required />
            <label for="preview-key">{m.deploy_tls_key_path()}</label>
            <Input id="preview-key" name="preview_tls_key_path" placeholder="/etc/tls/wildcard-key.pem" value={form && "previewKeyPath" in form ? form.previewKeyPath : ""} required />
          {/if}
        </Collapsible.Content>
      </Collapsible.Root>
    {/if}
    {#if form?.error}
      <Alert id="deployment-error" variant="destructive" class="my-4">{form.error}</Alert>
    {/if}
    <Button type="submit" size="lg">{m.edges_deploy_generate()}</Button>
    {#if !customTls}
      <p class="agreement">
        <ParaglideMessage message={m.edges_deploy_agreement}>
          {#snippet agreement({ children })}<a class="content-link" href="https://letsencrypt.org/repository/" target="_blank" rel="noreferrer">{@render children?.()}</a>{/snippet}
        </ParaglideMessage>
      </p>
    {/if}
  </form>
{/if}

<p class="back-link"><a class="content-link" href={localizeHref("/settings/edges")}>{m.deploy_back()}</a></p>

<style>
  section {
    margin-block: 28px;
  }

  .back-link {
    margin-top: 28px;
  }

  h2 {
    overflow-wrap: anywhere;
  }

  h3 {
    margin-top: 20px;
  }

  .preview-help {
    margin-block: 4px 12px;
  }

  .preview-help,
  .intro,
  .requirements,
  .agreement,
  .retry-help p {
    color: var(--muted-foreground);
    font-size: 14px;
    line-height: 1.6;
  }

  .requirements {
    margin-top: 8px;
    padding-left: 20px;
    list-style: disc;
  }

  .deployment-form {
    display: flex;
    align-items: flex-start;
    flex-direction: column;
    gap: 12px;
    margin-top: 24px;
  }

  .deployment-form label {
    font-size: 14px;
    font-weight: 500;
  }

  .deployment-field {
    width: 100%;
    max-width: 420px;
  }

  .agreement {
    max-width: 620px;
    margin: 0;
  }


  .retry-help {
    margin-top: 28px;
  }

  .another-link {
    margin-top: 20px;
    font-size: 14px;
  }
</style>
