// Compile crates/cairn-web to WebAssembly and put it in src/core/. Run it after
// changing cairn-core or cairn-web: `npm run core`. The result is committed, so
// building the web app (on Render, say) doesn't need Rust.
//
// Needs: rustup target add wasm32-unknown-unknown
//        cargo install wasm-bindgen-cli --version 0.2.131
import { execFileSync } from 'node:child_process';
import { statSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = dirname(fileURLToPath(import.meta.url));
const root = join(web, '..');
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, stdio: 'inherit' });

run('cargo', ['build', '-p', 'cairn-web', '--target', 'wasm32-unknown-unknown', '--profile', 'web']);
run('wasm-bindgen', [
  '--target', 'web',
  '--remove-name-section',
  '--remove-producers-section',
  '--out-dir', join(web, 'src/core'),
  join(root, 'target/wasm32-unknown-unknown/web/cairn_web.wasm'),
]);
console.log(`src/core/cairn_web_bg.wasm: ${Math.round(statSync(join(web, 'src/core/cairn_web_bg.wasm')).size / 1024)} KB`);
