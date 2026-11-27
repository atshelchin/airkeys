// A Safe with the phone as one owner, end to end (PROTOCOL §10): an anvil fork of Ethereum
// mainnet, the real Safe 1.4.1 contracts, a 2-of-3 Safe whose owners are the phone's EVM account
// #0 and two keys of the fork. The phone signs each Safe transaction as typed data; its digest
// must be the Safe's own safeTxHash, its signature alone must fall short of the threshold, and
// with a second owner's the Safe must execute: a call, then a delegatecall to MultiSend.
//
//   node e2e/safe.mjs            (needs anvil and cast from Foundry, and network access)
import { execFileSync } from 'node:child_process';
import { address, buildSigner, check, done, phone, phoneRefuses, rpc, start } from './lib.mjs';

const FORK = process.env.EVM_FORK_URL ?? 'https://ethereum-rpc.publicnode.com';
const PORT = 8548;
const URL = `http://127.0.0.1:${PORT}`;
// Safe 1.4.1 on Ethereum (safe-global/safe-deployments)
const SINGLETON = '0x41675C099F32341bf84BFc5382aF534df5C7461a';
const FACTORY = '0x4e1DCf7AD4e460CfD30791CCC4F9c8a4f820ec67';
const MULTISEND = '0x38869bf66a61cF6bDB996A6aE40D5853Fd43B526';
const FALLBACK = '0xfd0732Dc9E303f09fCEf3a7388Ad10A83459Ec99';
const ZERO = '0x0000000000000000000000000000000000000000';
const STRANGER = '0x000000000000000000000000000000000000dEaD';
const OTHER = '0x1111111111111111111111111111111111111111';
// anvil's first three keys: the executor, and the Safe's two other owners
const [EXECUTOR, OWNER_B, OWNER_C] = [
	'0xac0974bec39a17e36ba4a6b4d238ff944bacb478cbed5efcae784d7bf4f2ff80',
	'0x59c6995e998f97a5a0044966f0945389dc9e86dae88c7a8412f4603b6b78690d',
	'0x5de4111afa1a4b94908f83103eb1f1706367c2e68ca870fc3fb9a804cdab365a'
];

const cast = (...a) => execFileSync('cast', a).toString().trim();
const on = ['--rpc-url', URL];
const ETH = 10n ** 18n;
const balance = async (who) => BigInt(await rpc(URL, 'eth_getBalance', [who, 'latest']));
const SAFE_TX = 'address,uint256,bytes,uint8,uint256,uint256,uint256,address,address';

buildSigner();
const anvil = await start('anvil', ['--fork-url', FORK, '--port', String(PORT), '--chain-id', '1'], 'Listening on');
try {
	const phoneOwner = address('evm', 0);
	const owners = [phoneOwner, cast('wallet', 'address', OWNER_B), cast('wallet', 'address', OWNER_C)];
	console.log(`the phone's account #0 ${phoneOwner}`);

	// a 2-of-3 Safe, through the real factory
	const init = cast('calldata', 'setup(address[],uint256,address,bytes,address,address,uint256,address)', `[${owners.join(',')}]`, '2', ZERO, '0x', FALLBACK, ZERO, '0', ZERO);
	const salt = String(Date.now());
	const create = ['createProxyWithNonce(address,bytes,uint256)(address)', SINGLETON, init, salt];
	const safe = cast('call', FACTORY, ...create, '--from', cast('wallet', 'address', EXECUTOR), ...on);
	cast('send', FACTORY, create[0].replace('(address)', ''), ...create.slice(1), '--private-key', EXECUTOR, ...on);
	check(cast('call', safe, 'VERSION()(string)', ...on) === '"1.4.1"', `a Safe 1.4.1 at ${safe}`);
	check(cast('call', safe, 'isOwner(address)(bool)', phoneOwner, ...on) === 'true', "the phone's account is an owner");
	check(cast('call', safe, 'getThreshold()(uint256)', ...on) === '2', 'two of three owners must sign');
	await rpc(URL, 'anvil_setBalance', [safe, '0x' + (5n * ETH).toString(16)]);

	/** Signs `tx` with the phone and owner B, as the Safe's owners, and executes it. */
	async function approve(id, tx) {
		const nonce = Number(cast('call', safe, 'nonce()(uint256)', ...on));
		const message = { safeTxGas: '0', baseGas: '0', gasPrice: '0', gasToken: ZERO, refundReceiver: ZERO, ...tx, nonce };
		const typedData = {
			types: {
				EIP712Domain: [{ name: 'chainId', type: 'uint256' }, { name: 'verifyingContract', type: 'address' }],
				SafeTx: [
					{ name: 'to', type: 'address' }, { name: 'value', type: 'uint256' }, { name: 'data', type: 'bytes' },
					{ name: 'operation', type: 'uint8' }, { name: 'safeTxGas', type: 'uint256' }, { name: 'baseGas', type: 'uint256' },
					{ name: 'gasPrice', type: 'uint256' }, { name: 'gasToken', type: 'address' }, { name: 'refundReceiver', type: 'address' },
					{ name: 'nonce', type: 'uint256' }
				]
			},
			primaryType: 'SafeTx',
			domain: { chainId: 1, verifyingContract: safe },
			message
		};
		const fields = [message.to, message.value, message.data, String(message.operation), message.safeTxGas, message.baseGas, message.gasPrice, message.gasToken, message.refundReceiver];
		const reply = phone([], { airkeys: 1, type: 'evm-sign', id, from: { index: 0, address: phoneOwner }, typedData });
		check(reply.type === 'evm-signed' && reply.id === id && reply.address === phoneOwner, `${id}: the phone signs`);
		const safeTxHash = cast('call', safe, `getTransactionHash(${SAFE_TX},uint256)(bytes32)`, ...fields, String(nonce), ...on);
		check(reply.digest === safeTxHash, `${id}: the phone's digest is the Safe's safeTxHash ${safeTxHash.slice(0, 10)}…`);
		// the phone alone is one owner of two
		let alone = '';
		try {
			execFileSync('cast', ['call', safe, 'checkSignatures(bytes32,bytes,bytes)', safeTxHash, '0x', reply.signature, ...on], { stdio: 'pipe' });
		} catch (e) {
			alone = String(e.stderr ?? e);
		}
		check(/GS020/.test(alone), `${id}: the phone's signature alone falls short of the threshold (GS020)`);
		// with owner B's: sorted by owner, as the Safe reads them
		const theirs = cast('wallet', 'sign', '--no-hash', '--private-key', OWNER_B, safeTxHash);
		const sigs = [[phoneOwner, reply.signature], [owners[1], theirs]].sort((a, b) => (BigInt(a[0]) < BigInt(b[0]) ? -1 : 1));
		const signatures = '0x' + sigs.map(([, s]) => s.slice(2)).join('');
		cast('call', safe, 'checkSignatures(bytes32,bytes,bytes)', safeTxHash, '0x', signatures, ...on);
		check(true, `${id}: the Safe accepts the two owners' signatures`);
		const out = JSON.parse(cast('send', safe, `execTransaction(${SAFE_TX},bytes)`, ...fields, signatures, '--private-key', EXECUTOR, '--json', ...on));
		const success = cast('keccak', 'ExecutionSuccess(bytes32,uint256)');
		check(out.status === '0x1' && out.logs.some((l) => l.topics[0] === success), `${id}: the Safe executes it`);
		check(Number(cast('call', safe, 'nonce()(uint256)', ...on)) === nonce + 1, `${id}: the Safe's nonce moves on`);
	}

	const before = await balance(STRANGER);
	await approve('safe-call', { to: STRANGER, value: String(ETH), data: '0x', operation: 0 });
	check((await balance(STRANGER)) - before === ETH, 'a call: the stranger received 1 ETH from the Safe');

	// a delegatecall to MultiSend: 0.1 ETH to the stranger and 0.2 ETH to another, in one transaction
	const packed = (to, value) => '00' + to.slice(2).toLowerCase() + value.toString(16).padStart(64, '0') + '0'.repeat(64);
	const txs = '0x' + packed(STRANGER, ETH / 10n) + packed(OTHER, ETH / 5n);
	const data = cast('calldata', 'multiSend(bytes)', txs);
	const [s0, o0] = [await balance(STRANGER), await balance(OTHER)];
	await approve('safe-multisend', { to: MULTISEND, value: '0', data, operation: 1 });
	check((await balance(STRANGER)) - s0 === ETH / 10n && (await balance(OTHER)) - o0 === ETH / 5n, 'a delegatecall to MultiSend: both transfers made');

	// the phone refuses to sign for another wallet's account
	const foreign = { airkeys: 1, type: 'evm-sign', id: 'x', from: { index: 0, address: owners[1] }, message: '0x00' };
	check(/another wallet/.test(phoneRefuses(foreign)), 'refuses a request for another wallet');
} finally {
	anvil.kill();
}
done();
