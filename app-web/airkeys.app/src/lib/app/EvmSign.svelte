<script lang="ts">
	// Typed data (a Safe transaction) or a message for an EVM account to sign, blind (PROTOCOL
	// §10): pasted here, read and hashed as the phone will, shown to the phone as a code, and the
	// phone's signature checked before it is given out. The phone computes the digest again; the
	// digits are how the person sees that the two, and Elume, agree.
	import {
		checkEvmSigned,
		digits,
		evmSignRequest,
		payloadDigest,
		readEvmSigned,
		readPastedMessage,
		readPastedTypedData,
		type Payload
	} from '#lib/evmSign.ts';
	import { encode, newId, MAX_MESSAGE, type Account } from '#lib/protocol.ts';
	import { registry } from '#lib/registry.ts';
	import { codeSpeed, store } from '#lib/state.svelte.ts';
	import { formatUnits } from '#lib/units.ts';
	import { hex } from '@scure/base';
	import CodeCanvas from '#lib/lumen/CodeCanvas.svelte';
	import SpeedControl from '#lib/lumen/SpeedControl.svelte';
	import CameraScan from '#lib/lumen/CameraScan.svelte';
	import Json from '#lib/ui/Json.svelte';
	import Address from '#lib/ui/Address.svelte';
	import { t } from '#lib/i18n/index.svelte.ts';

	let { account: first, back }: { account: Account; back: () => void } = $props();

	const accounts = $derived(store.accounts.filter((a) => a.network === 'evm'));
	// svelte-ignore state_referenced_locally
	let index = $state(first.index);
	const account = $derived(accounts.find((a) => a.index === index) ?? first);

	type Step = 'input' | 'request' | 'reply' | 'done';
	let step = $state<Step>('input');
	let kind = $state<'typed' | 'message'>('typed');
	let typedText = $state('');
	let messageText = $state('');
	let playAt = $state(codeSpeed());
	let reading = $state(false);
	let problem = $state('');
	let signature = $state('');
	let copied = $state('');

	/** What is pasted, read as the phone reads it: the payload, or why not. */
	const read = $derived.by((): { payload: Payload; asHex?: boolean } | { error: string } | null => {
		const text = kind === 'typed' ? typedText : messageText;
		if (!text.trim()) return null;
		try {
			if (kind === 'typed') return { payload: { typedData: readPastedTypedData(text) } };
			const m = readPastedMessage(text);
			return { payload: { message: m.bytes }, asHex: m.hex };
		} catch (e) {
			return { error: (e as Error).message };
		}
	});
	const payload = $derived(read && 'payload' in read ? read.payload : null);
	const digest = $derived(payload ? payloadDigest(payload) : null);
	const typed = $derived(payload && 'typedData' in payload ? payload.typedData : null);
	// a new request, and a new id, for anything else pasted or another account
	const request = $derived(payload ? evmSignRequest(newId(), account, payload) : null);
	const bytes = $derived(request ? encode(request) : new Uint8Array());
	const tooLarge = $derived(bytes.length > MAX_MESSAGE);

	/** "Ethereum", "Base", "Chain 12345": the registry's name, as the phone names it. */
	function chainName(id: bigint | undefined): string | null {
		if (id === undefined) return null;
		const c = registry.evm.find((x) => x.chainId !== undefined && BigInt(x.chainId) === id);
		return c ? c.name : t.sign.chain(id.toString());
	}
	const symbol = (id: bigint | undefined) =>
		registry.evm.find((x) => x.chainId !== undefined && BigInt(x.chainId) === id)?.symbol ?? '';

	function replied(reply: Uint8Array) {
		problem = '';
		try {
			signature = checkEvmSigned(readEvmSigned(reply), request!, digest!);
			step = 'done';
		} catch (e) {
			problem = (e as Error).message;
		}
	}

	async function copy() {
		try {
			await navigator.clipboard.writeText(signature);
			copied = t.sign.copied;
		} catch {
			copied = t.sign.notCopied;
		}
		setTimeout(() => (copied = ''), 1500);
	}

	function again() {
		typedText = messageText = signature = problem = '';
		step = 'input';
	}
</script>

<div class="stack narrow">
	<div class="row">
		<button class="ghost" onclick={back}>← EVM #{account.index}</button>
	</div>
	<h2>{t.sign.title}</h2>

	{#if step === 'input'}
		<div class="card stack">
			<div class="row choose">
				<label class="grow">
					<span class="label">{t.sign.account}</span>
					<select bind:value={index}>
						{#each accounts as a (a.index)}
							<option value={a.index}
								>#{a.index} · {a.address.slice(0, 8)}…{a.address.slice(-6)}</option
							>
						{/each}
					</select>
				</label>
				<div class="kinds" role="group" aria-label={t.sign.title}>
					<button
						class:on={kind === 'typed'}
						aria-pressed={kind === 'typed'}
						onclick={() => (kind = 'typed')}>{t.sign.typed}</button
					>
					<button
						class:on={kind === 'message'}
						aria-pressed={kind === 'message'}
						onclick={() => (kind = 'message')}>{t.sign.message}</button
					>
				</div>
			</div>
			{#if kind === 'typed'}
				<textarea
					bind:value={typedText}
					rows="9"
					spellcheck="false"
					autocomplete="off"
					placeholder={t.sign.typedPlaceholder}></textarea>
			{:else}
				<textarea
					bind:value={messageText}
					rows="5"
					spellcheck="false"
					autocomplete="off"
					placeholder={t.sign.messagePlaceholder}></textarea>
			{/if}

			{#if read && 'error' in read}
				<div class="notice danger" role="alert">{read.error}</div>
			{:else if digest && payload}
				<div class="digits">
					<div class="stack tight">
						<span class="label">{t.sign.compare}</span>
						<b class="big mono">{digits(digest)}</b>
					</div>
					<div class="what stack tight">
						{#if typed?.safe}
							<b
								>{t.sign.safeTx} · {chainName(typed.domain.chainId)}
								{#if typed.safe.operation === 1}<span class="pill warn">{t.sign.delegatecall}</span
									>{/if}</b
							>
							<span class="small"
								>{t.sign.safeAt}
								<Address address={typed.domain.verifyingContract!} size={13} /></span
							>
							<span class="small"
								>→ <Address address={typed.safe.to} size={13} />
								{#if typed.safe.value > 0n}· {formatUnits(typed.safe.value, 18)}
									{symbol(typed.domain.chainId)}{/if}
								{#if typed.safe.data.length}· {t.sign.dataBytes(typed.safe.data.length)}{/if}</span
							>
						{:else if typed}
							<b>{typed.primaryType}{typed.domain.name ? ` · ${typed.domain.name}` : ''}</b>
							{#if typed.domain.chainId !== undefined}<span class="small"
									>{chainName(typed.domain.chainId)}</span
								>{/if}
						{:else if 'message' in payload}
							<b
								>{read && 'asHex' in read && read.asHex
									? t.sign.asHex(payload.message.length)
									: t.sign.asText(payload.message.length)}</b
							>
						{/if}
						<span class="small mono hash"
							>{typed?.safe ? t.sign.safeTxHash : t.sign.digest} 0x{hex.encode(digest)}</span
						>
					</div>
				</div>
				<p class="small">{t.sign.digitsNote}</p>
			{/if}
			{#if !accounts.length}<div class="notice warn small">{t.sign.noAccount}</div>{/if}
			{#if tooLarge}<div class="notice danger" role="alert">{t.protocol.tooLarge}</div>{/if}
			<button
				class="primary"
				disabled={!request || tooLarge}
				onclick={() => ((reading = false), (step = 'request'))}>{t.sign.show}</button
			>
		</div>
	{:else if step === 'request' && request && digest}
		<!-- the whole window, as a transfer's request: a line above the code, controls below -->
		<div class="showing">
			<p class="lead">
				{t.sign.requestBefore}<b>{t.send.scanRequest}</b>{t.sign.requestAfter(digits(digest))}
				<button class="link" onclick={() => (reading = !reading)}
					>{reading ? t.code.showCode : t.send.codeSays}</button
				>
			</p>
			<div class="area">
				{#if reading}
					<div class="json"><Json value={request} /></div>
				{:else}
					<CodeCanvas data={bytes} name="airkeys-evm-sign.json" speed={playAt} />
				{/if}
			</div>
			<div class="bar">
				<SpeedControl bind:speed={playAt} />
				<button onclick={() => (step = 'input')} aria-label={t.send.back}
					><span class="wide">{t.send.back}</span><span class="short" aria-hidden="true">←</span
					></button
				>
				<button class="primary" onclick={() => (step = 'reply')}>{t.send.scanReply}</button>
			</div>
		</div>
	{:else if step === 'reply'}
		<p class="dim">{t.send.replyLead}</p>
		<CameraScan onmessage={replied} />
		{#if problem}<div class="notice danger" role="alert">{problem}</div>{/if}
		<div>
			<button onclick={() => ((problem = ''), (reading = false), (step = 'request'))}
				>{t.send.showAgain}</button
			>
		</div>
	{:else if step === 'done' && digest}
		<div class="card stack">
			<div class="row">
				<span class="pill safe">{t.sign.signed}</span>
				<b class="mono">{digits(digest)}</b>
				<span class="small grow"
					>#{account.index} · {account.address.slice(0, 8)}…{account.address.slice(-6)}</span
				>
			</div>
			<div class="stack tight">
				<span class="label">{t.sign.signature}</span>
				<code class="signature">{signature}</code>
			</div>
			<p class="small">{t.sign.checked}</p>
			<div class="row">
				<button class="primary grow" onclick={copy}>{copied || t.sign.copy}</button>
				<button onclick={again}>{t.sign.another}</button>
			</div>
		</div>
	{/if}
</div>

<style>
	.narrow {
		max-width: 680px;
	}
	.tight {
		gap: 4px;
	}
	.choose {
		align-items: flex-end;
		flex-wrap: wrap;
	}
	.choose label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		min-width: 220px;
	}
	.kinds {
		display: flex;
		padding: 3px;
		border-radius: 12px;
		background: var(--bg);
		border: 1px solid var(--stroke);
	}
	.kinds button {
		padding: 9px 14px;
		border: 0;
		border-radius: 9px;
		background: none;
		color: var(--dim);
		font-size: 14px;
	}
	.kinds button.on {
		background: var(--raised);
		color: var(--text);
	}
	textarea {
		resize: vertical;
		font-size: 13px;
		line-height: 1.5;
	}
	/* the point of the page: eight digits, large, beside what they are of */
	.digits {
		display: flex;
		gap: 22px;
		align-items: flex-start;
		flex-wrap: wrap;
		padding: 16px 18px;
		border-radius: 14px;
		background: color-mix(in srgb, var(--lamp) 7%, var(--raised));
		border: 1px solid color-mix(in srgb, var(--lamp) 35%, var(--stroke));
	}
	.big {
		font-size: 40px;
		line-height: 1.1;
		letter-spacing: 0.06em;
		color: var(--lamp);
	}
	.what {
		flex: 1 1 260px;
		min-width: 0;
	}
	.what .pill {
		margin-left: 6px;
		vertical-align: 2px;
	}
	.hash,
	.signature {
		word-break: break-all;
	}
	.signature {
		display: block;
		padding: 12px 14px;
		border-radius: 12px;
		background: var(--bg);
		border: 1px solid var(--stroke);
		font: 13px/1.6 var(--mono);
	}
	/* as a transfer's request (Send.svelte): the code takes the window */
	.showing {
		position: fixed;
		inset: 0;
		z-index: 10;
		display: flex;
		flex-direction: column;
		background: var(--bg);
	}
	.lead {
		margin: 0;
		padding: 8px 16px;
		font-size: 14px;
		line-height: 20px;
		color: var(--dim);
		text-align: center;
	}
	.lead .link {
		padding: 0 0 0 6px;
		border: 0;
		background: none;
		color: var(--lamp);
		font: inherit;
		font-weight: 600;
	}
	.area {
		position: relative;
		flex: 1;
		min-height: 0;
	}
	.json {
		position: absolute;
		inset: 0;
		overflow: auto;
		padding: 16px;
	}
	.bar {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: center;
		gap: 8px;
		padding: 8px 12px max(8px, env(safe-area-inset-bottom));
	}
	.bar button {
		padding: 10px 14px;
		white-space: nowrap;
	}
	.bar .short {
		display: none;
	}
	@media (max-width: 520px) {
		.lead {
			font-size: 13px;
			line-height: 18px;
		}
		.bar {
			flex-wrap: nowrap;
			gap: 6px;
			padding-inline: 8px;
		}
		.bar button {
			padding: 9px 10px;
			font-size: 14px;
		}
		.bar .wide {
			display: none;
		}
		.bar .short {
			display: inline;
		}
		.big {
			font-size: 34px;
		}
	}
</style>
