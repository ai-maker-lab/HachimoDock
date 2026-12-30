// Offline SDK regression. Set HACHI_CLANG to a wasm32-capable Clang with wasm-ld.
// Synthetic messages only. No window, device, network or live input.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {test} from 'node:test';

const sdk = fileURLToPath(new URL('../sdk', import.meta.url));
const tag = '\tHACHI-KEY/1\t';
function build(source) {
    const binary = execFileSync(process.env.HACHI_CLANG || 'clang', [
        '--no-default-config', '--target=wasm32-unknown-unknown', '-mcpu=mvp',
        '-std=c11', '-ffreestanding', '-fno-builtin', '-Oz', '-nostdlib',
        '-Wall', '-Wextra', '-Werror', '-I', sdk, '-Wl,--no-entry,--export-memory,-z,stack-size=64',
        '-x', 'c', '-', '-o', '-',
    ], {input: source});
    return new WebAssembly.Module(binary);
}
function decoder(enabled) {
    const module = build(
        '#define HACHI_DESKTOP_INPUT 3\n#define HACHI_DESKTOP_KEYS ' + Number(enabled) + '\n' +
        '#include "hachi_input.h"\n' +
        'static hachi_input_text_t line;\n' +
        'HACHI_EXPORT(push) int push(int a, int b) { return hachi_input_text_push(&line, a, b); }\n' +
        'HACHI_EXPORT(raw) int raw(void) { return hachi_input_key(&line) != 0; }\n' +
        'HACHI_EXPORT(parse) unsigned parse(int optional) {\n' +
        '    unsigned flags = 255;\n' +
        '    const char *code = hachi_input_key_code(&line, optional ? 0 : &flags);\n' +
        '    return (code ? (unsigned)(code - line.utf8) << 8 : 0) | flags;\n' +
        '}\n');
    assert.deepEqual(WebAssembly.Module.imports(module), []);
    assert.equal(WebAssembly.Module.customSections(module, 'hachi-keys-v1').length, Number(enabled));
    return new WebAssembly.Instance(module).exports;
}
function send(text, push) {
    const bytes = Buffer.from(text);
    const padded = Buffer.concat([bytes, Buffer.alloc(3)]);
    for (let i = 0; i < bytes.length; i += 4)
        push(padded.readInt32LE(i), bytes.length * 256 + i, i + 4 >= bytes.length);
}

test('all 88 supported main codes and 16 canonical modifier masks borrow the exact suffix', () => {
    const guest = decoder(true);
    const codes = [
        ...Array.from('ABCDEFGHIJKLMNOPQRSTUVWXYZ', c => 'Key' + c),
        ...Array.from({length: 10}, (_, i) => ['Digit' + i, 'Numpad' + i]).flat(),
        ...Array.from({length: 12}, (_, i) => 'F' + (i + 1)),
        ...('ArrowUp ArrowDown ArrowLeft ArrowRight Enter Space Backspace Delete Home End PageUp PageDown ' +
            'Insert NumpadAdd NumpadSubtract NumpadMultiply NumpadDivide NumpadDecimal NumpadEnter Minus ' +
            'Equal BracketLeft BracketRight Backslash Semicolon Quote Comma Period Slash Backquote').split(' '),
    ];
    assert.equal(new Set(codes).size, 88);
    for (let mask = 0; mask < 16; ++mask) {
        const prefix = tag + ['ctrl+', 'alt+', 'shift+', 'meta+'].filter((_, i) => mask & (1 << i)).join('');
        for (const code of codes) {
            send(prefix + code, (word, header, last) => {
                assert.equal(guest.push(word, header), Number(last));
                if (!last) assert.equal(guest.parse(0), 0);
            });
            assert.equal(guest.raw(), 1);
            assert.equal(guest.parse(0), prefix.length * 256 + mask);
            assert.equal(guest.parse(1), prefix.length * 256 + 255);
        }
    }
});

test('ordinary text, undeclared input and malformed or unordered keys never yield a code or mask', () => {
    const disabled = decoder(false);
    send(tag + 'KeyA', disabled.push);
    assert.equal(disabled.parse(0), 0);
    assert.equal(disabled.raw(), 0);
    const guest = decoder(true);
    for (const text of ['KeyA', ['ctrl', 'shift', 'KeyA'].join('+'), '测试', tag, 'x' + tag + 'KeyA',
        ...['ctrl+', 'alt++KeyA', 'ctrl+ctrl+KeyA', 'shift+ctrl+KeyA', 'meta+shift+Space',
            'CTRL+KeyA', 'ctrl+Unknown', 'KeyAA', 'F0', 'F13', 'Digit10', 'Numpad', 'Arrow',
            'KeyA\0x', 'Space\0', 'a'.repeat(192 - tag.length)].map(key => tag + key)]) {
        send(text, guest.push);
        assert.equal(guest.parse(0), 0);
        assert.equal(guest.parse(1), 255);
    }
});

test('the guide example keeps synthetic activity totals independent of the chord highlight', () => {
    const manual = readFileSync(new URL('../references/hachiapp.md', import.meta.url), 'utf8');
    const example = manual.split('## 电脑输入\n')[1].match(/^    #define HACHI_DESKTOP_INPUT 3\n(?:    .*\n)+/m)[0];
    const texts = [], colors = [];
    const {exports: guest} = new WebAssembly.Instance(build(example), {hachi: {
        canvas640() {},
        rect(x, y, w, h, color) { colors.push(color); },
        text(x, y, px, rgb, ptr, n) { texts.push(Buffer.from(guest.memory.buffer, ptr, n).toString()); },
    }});
    guest.hachi_init();
    guest.hachi_event(9, 0, 0);
    guest.hachi_event(9, 3, 0);
    for (const [message, label, lit] of [
        [tag + 'KeyA', 'A', true], [tag + 'ctrl+shift+KeyA', 'Ctrl+Shift+A', true],
        [tag + 'shift+ctrl+KeyA', 'A', false], [tag + 'ctrl+ctrl+KeyA', 'A', false],
        ['ctrl+shift+KeyA', 'A', false],
    ]) {
        send(message, (a, b) => guest.hachi_event(10, a, b));
        guest.hachi_frame(33);
        assert.deepEqual(texts.slice(-2), [label, '3']);
        assert.equal(colors.at(-1), lit ? 0xffb649 : 0xdedede);
        for (let i = 0; i < 5; ++i) guest.hachi_frame(33);
        assert.equal(colors.at(-1), 0xdedede);
    }
});
