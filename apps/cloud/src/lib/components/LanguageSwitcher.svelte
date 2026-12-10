<script lang="ts">
	import CheckIcon from 'phosphor-svelte/lib/CheckIcon';
	import TranslateIcon from 'phosphor-svelte/lib/TranslateIcon';
	import { capturePublicEvent } from '$lib/analytics';
	import { page } from '$app/state';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu/index.js';
	import { languageCookie, localeInfo } from '$lib/locales';
	import { m } from '$lib/paraglide/messages';
	import { deLocalizeHref, getLocale, locales, localizeHref } from '$lib/paraglide/runtime';

	const path = $derived(deLocalizeHref(`${page.url.pathname}${page.url.search}${page.url.hash}`));
</script>

<DropdownMenu.Root>
	<DropdownMenu.Trigger class="theme-trigger focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring" aria-label={m.language_label()}>
		<TranslateIcon size={16} />
	</DropdownMenu.Trigger>
	<DropdownMenu.Content align="end" class="w-max min-w-0 p-1">
		{#each locales as locale (locale)}
			<DropdownMenu.Item class="py-1.5 whitespace-nowrap">
				{#snippet child({ props })}
					<!-- A full reload loads the messages and server data of the new locale. -->
					<a
						{...props}
						href={localizeHref(path, { locale })}
						onclick={() => {
							const from = getLocale();
							if (from !== locale) void capturePublicEvent("locale_switched", { from, to: locale });
							document.cookie = `${languageCookie.name}=${locale}; Path=/; Max-Age=${languageCookie.maxAge}; SameSite=Lax${location.protocol === 'https:' ? '; Secure' : ''}`;
						}}
						hreflang={locale}
						lang={locale}
						aria-current={locale === getLocale() ? 'true' : undefined}
						data-sveltekit-reload
					>
						<span class="flex-1">{localeInfo[locale].name}</span>
						{#if locale === getLocale()}<CheckIcon />{/if}
					</a>
				{/snippet}
			</DropdownMenu.Item>
		{/each}
	</DropdownMenu.Content>
</DropdownMenu.Root>
