/** [Input] Public tracked and unignored files. [Output] A fail-closed credential/artifact gate.
 * [Pos] Public source CI; complementary to Gitleaks, not a full security audit. */
import { execFileSync } from 'node:child_process';
import { readFileSync, lstatSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { homedir } from 'node:os';
import { createHash } from 'node:crypto';
// Content digests, not Git object IDs or private image data.
const BLOCKED_PUBLICATION_MEDIA = new Set([
  'dba713d4f929eb69e7537fcac84bc4ff92dde2eb89f55bfa32ed999e30c0f746',
  '6eec1e03174f797057e27074a67569cf64b82423cf80405d4109888af88f6ffd',
]);
const root = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const paths = execFileSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z'], {cwd: root})
  .toString().split('\0').filter(Boolean);
const problems = [];
for (const file of new Set(paths)) {
  // This checkout is distributed as source. Reject accidental imports even
  // when an ignored directory has been force-added to the Git index.
  const normalized = file.normalize("NFKC").replaceAll("\\", "/");
  if (/(?:^|\/)(?:server|deploy|backups?|integration-evidence|private|\.work|\.ssh|\.aws|\.gnupg)(?:\/|$)/i.test(normalized)
      || /^scripts\/release\//i.test(normalized)
      || /(?:^|\/)(?:\.folder\.md|handoff\.md|\.npmrc|\.netrc|credentials\.json|id_(?:rsa|ed25519))$/i.test(normalized)
      || /\.(?:bak|dump|sql|db(?:3)?(?:-wal|-shm)?|kdbx|har|mobileprovision|jks)$/i.test(normalized)) {
    problems.push("Restricted source, operations, or data file detected. Review staged paths locally.");
    continue;
  }
  // These two hand-written fixtures emulate the upstream package layout, not build output.
  const testFixture = /^pc\/src-tauri\/bridge\/packages\/agent-session-bus\/test\/fixtures\/fake-openclaw\/dist\/(?:index|plugin-sdk\/agent-runtime)\.js$/.test(file);
  if (!testFixture && /(?:^|\/)(?:node_modules|dist|target|generated-runtime|\.runtime-cache|\.vite|\.pio|managed_components|legacy|\.claude|\.codex)(?:\/|$)/.test(file)
      || /(?:\.internal-build-|bundle-secrets\.env|\.p8$|\.p12$|\.pfx$|\.pem$|\.key$|\.kdbx$|\.sqlite(?:3)?(?:-wal|-shm)?$|toolchains\.local\.json$|\.log$|\.dmg$|\.exe$|\.msi$|\.jsonl$)/i.test(file)
      || /(?:^|\/)\.env(?:\.|$)/.test(file) && !file.endsWith('.env.example')) problems.push(`${file}: forbidden publication input`);
  if (/^pc\/src-tauri\/firmware\/esp32-p4\/.*\.bin$/i.test(file)) {
    problems.push(`${file}: generated application image must be staged from a release`);
  }
  const absolute = resolve(root, file);
  if (lstatSync(absolute).isSymbolicLink()) { problems.push(`${file}: symlink requires review`); continue; }
  const bytes = readFileSync(absolute);
  if (/\.(?:png|jpe?g|webp|gif)$/i.test(file) && BLOCKED_PUBLICATION_MEDIA.has(createHash('sha256').update(bytes).digest('hex'))) {
    problems.push(`${file}: previously removed unredacted media`);
  }
  // Scan ASCII credential markers in binary assets as well as source text.
  // Null bytes in a generated firmware image must not bypass this check.
  const text = bytes.toString();
  // mbedTLS embeds the PEM parser's delimiter strings as NUL-terminated
  // literals. Keep rejecting all other delimiters, including PEM blocks.
  const p4Image = /^pc\/src-tauri\/firmware\/esp32-p4\/firmware(?:-v3|-pico-v[13])?\.bin$/.test(file)
    && bytes.length >= 32 && bytes[0] === 0xe9 && bytes.readUInt16LE(12) === 18;
  const privateKey = [...text.matchAll(/-----BEGIN (?:RSA |EC |OPENSSH |DSA |ENCRYPTED )?PRIVATE KEY-----/g)]
    .some((match) => !p4Image || text[match.index + match[0].length] !== '\0');
  if (privateKey
      || /\b(?:ark-[a-f0-9-]{25,}|sk-[A-Za-z0-9_-]{24,}|gh[pousr]_[A-Za-z0-9]{24,}|AKIA[0-9A-Z]{16}|ASIA[0-9A-Z]{16}|glpat-[A-Za-z0-9_-]{20,}|AIza[0-9A-Za-z_-]{30,})/.test(text)) {
    problems.push(`${file}: potential credential; value redacted`);
  }
  if (text.includes(`${homedir()}/`)) problems.push(`${file}: personal build path`);
  if (/\bgit\.n\.[a-z0-9.-]+\b/i.test(text)) problems.push(`${file}: private repository endpoint`);
  // Text-only policy checks do not apply to resolved binary assets.
  if (bytes.includes(0)) continue;
  if ((/^pc\/docs\//.test(file) || /^(?:README(?:\.en)?\.md|firmware\/README\.md)$/.test(file)) && /\.md$/.test(file)
      && /内部版本有意保留|保留明确授权的内部凭据\/CA|内部版批准的凭据\/CA|本机正式库已移动到私有|本机证据在工作区同级|内部 Windows 包：|当前内部构建|两项已授权 Key|两张企业 CA|仅限内部流转/.test(text)) {
    problems.push(`${file}: private delivery or local acceptance notes`);
  }
  if (text.startsWith('version https://git-lfs.github.com/spec/v1\n')) {
    problems.push(`${file}: unresolved LFS pointer; public resources must be available in ordinary Git`);
  }
}
if (problems.length) { console.error(problems.join('\n')); process.exit(1); }
console.log(`Source publication checks passed for ${paths.length} paths.`);
