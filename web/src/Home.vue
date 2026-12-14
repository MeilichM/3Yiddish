<script setup lang="ts">
import Example from './Example.vue'
import { ref } from 'vue'
import Night from './Night.vue'
declare const __THREE__: string
declare const __WORD__: string
declare const __APP_RELEASES__: {
  name: string
  os: string
  arch: string
  tag: string
  hash: string
  size: number
}[]
const files = __APP_RELEASES__
const logo = [__THREE__, __WORD__]
document.title = 'Yiddish, in writing · 3Yiddish'
const modes = [
  {
    label: 'Transcribe',
    body: 'Record a voice note or open a lecture. Tap a timed word to hear it again, then correct it right in the transcript.',
    line: 'The story begins by the lake.',
  },
  {
    label: 'Translate',
    body: 'Turn spoken Yiddish into English, or translate written messages in either direction.',
    line: 'We stayed until the stars came out.',
  },
  {
    label: 'Live Reader',
    body: 'Follow a conversation in large, moving captions. Scroll back to catch a phrase you missed. Live Reader runs on your device.',
    line: 'Look up at the sky.',
  },
]
const mode = ref(0)
const osNames: Record<string, string> = {
  windows: 'Windows',
  macos: 'macOS',
  linux: 'Linux',
  android: 'Android',
}
const selected = ref(files[0]?.os ?? 'linux')
const cli = ref(false)
const copied = ref('')
async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    copied.value = text
  } catch {
    copied.value = 'error'
  }
}
function command(windows: boolean) {
  const path = cli.value
    ? 'https://github.com/TripleU613/3Yiddish/releases/latest/download/install'
    : 'https://yiddish.tripleu.org/install-app'
  return windows
    ? 'irm ' + path + '.ps1 | iex'
    : 'curl -fsSL ' + path + '.sh | sh'
}
</script>

<template>
  <div class="home">
    <section class="hero">
      <Night />
      <div class="moon" aria-hidden="true"></div>
      <header>
        <a href="/" class="brand" aria-label="3Yiddish" dir="ltr"
          ><i
            v-for="src in logo"
            :key="src"
            :style="{ maskImage: 'url(' + src + ')' }"
          ></i
        ></a>
        <nav>
          <a href="/rankings">Contributors</a>
          <a href="/benchmark">Benchmark</a>
        </nav>
        <a class="terminal" href="#download" @click="cli = true"
          ><span aria-hidden="true">›_</span> Terminal</a
        >
      </header>
      <div class="pitch">
        <div class="signal" aria-hidden="true">
          <i
            v-for="n in 29"
            :key="n"
            :style="{
              '--n': n,
              height:
                4 +
                32 * Math.sin(n * 0.55) ** 2 * Math.sin(n * 0.105) ** 2 +
                'px',
            }"
          ></i>
        </div>
        <h1>
          Yiddish,
          <em>in writing.</em>
        </h1>
        <p>
          Turn Yiddish voice notes, conversations and lectures into text you can
          edit, translate and share.
        </p>
        <div class="cta">
          <a class="primary" href="#download" @click="cli = false"
            >{{ files.length ? 'Get 3Yiddish' : 'Get started' }}
            <svg
              width="18"
              height="18"
              fill="none"
              stroke="currentColor"
              stroke-width="2"
              viewBox="0 0 24 24"
            >
              <path d="M12 3v17m-7-7 7 7 7-7" /></svg
          ></a>
          <a href="#preview">See how it works</a>
        </div>
      </div>
    </section>
    <main>
      <section id="preview">
        <div>
          <small>01 / The app</small>
          <h2>From speech to text.</h2>
          <div class="switch">
            <button
              v-for="(m, i) in modes"
              :key="i"
              :aria-pressed="mode === i"
              @click="mode = i"
            >
              {{ m.label }}
            </button>
          </div>
          <p>{{ modes[mode].body }}</p>
        </div>
        <Example :key="mode" :mode="mode" :line="modes[mode].line" />
      </section>
      <section id="download">
        <small>02 / Installation</small>
        <h2>Get 3Yiddish</h2>
        <div class="switch">
          <button :aria-pressed="!cli" @click="cli = false">
            Desktop & Android
          </button>
          <button :aria-pressed="cli" @click="cli = true">Terminal</button>
        </div>
        <p v-if="!cli && !files.length">
          The app is in private testing. Downloads for Windows, macOS, Linux and
          Android will appear here as builds become available.
        </p>
        <template v-else>
          <p v-if="cli">
            These commands install the standalone CLI. They require access to
            the latest public CLI release.
          </p>
          <template v-else>
            <div class="platforms">
              <button
                v-for="os in [...new Set(files.map((f) => f.os))]"
                :key="os"
                :aria-pressed="selected === os"
                @click="selected = os"
              >
                {{ osNames[os] }}
              </button>
            </div>
            <article
              v-for="file in files.filter((f) => f.os === selected)"
              :key="file.name"
            >
              <a
                :href="
                  'https://github.com/TripleU613/3Yiddish/releases/download/' +
                  file.tag +
                  '/' +
                  file.name
                "
                dir="ltr"
                >↓ {{ file.name }}</a
              >
              <span dir="ltr"
                >{{ file.tag.slice(5) }} ·
                {{ (file.size / 1048576).toFixed(1) }} MiB</span
              >
              <details>
                <summary>SHA-256</summary>
                <code dir="ltr">{{ file.hash }}</code>
              </details>
            </article>
          </template>
          <template v-for="win in [false, true]" :key="String(win)">
            <div
              v-if="
                cli ||
                (selected !== 'android' && (selected === 'windows') === win)
              "
              class="command"
            >
              <strong>{{
                win
                  ? 'Windows · PowerShell'
                  : cli
                    ? 'Linux · macOS · Termux'
                    : osNames[selected]
              }}</strong>
              <div dir="ltr">
                <code>{{ command(win) }}</code><button
                  @click="copy(command(win))"
                >
                  {{ copied === command(win) ? 'Copied' : 'Copy' }}
                </button>
              </div>
            </div>
          </template>
          <p v-if="copied === 'error'" role="status">
            Select the command to copy it manually.
          </p>
        </template>
        <p>
          Hosted transcription uses JTech Forums sign-in and credits. Local
          processing requires a compatible model.
        </p>
      </section>
      <footer>
        <a href="/" class="brand" aria-label="3Yiddish home"
          ><i
            v-for="src in logo"
            :key="src"
            :style="{ maskImage: 'url(' + src + ')' }"
          ></i></a
        ><a href="/rankings">Contributors</a><a href="/benchmark">Benchmark</a>
      </footer>
    </main>
  </div>
</template>
<style scoped>
.home {
  background:
    radial-gradient(ellipse 40% 18% at 80% 56%, #22346688, transparent),
    radial-gradient(ellipse 50% 32% at 0% 95%, #24275d80, transparent), #0c122a;
  --ink: #f6f7ff;
  --accent: #a4beff;
  color: var(--ink);
}
.hero {
  position: relative;
  isolation: isolate;
  min-height: max(670px, 96svh);
  overflow: hidden;
  background: #101937;
}
.hero:after {
  content: '';
  position: absolute;
  inset: 89% 0 0;
  pointer-events: none;
  background: linear-gradient(transparent, #0c122a);
}
header {
  position: relative;
  border: 0;
  padding-block: 25px;
  width: min(1180px, 89%);
  z-index: 2;
}
header a,
.terminal,
.cta a {
  color: #e5ebff;
  font-size: 15px;
}
.terminal,
.cta a {
  border: 1px solid #b7cfff44;
  background: #141e3b80;
  border-radius: 12px;
}
.terminal {
  gap: 10px;
  padding: 0 16px;
}
.terminal span {
  color: #ff92b0;
  font: 700 20px monospace;
}
.terminal,
.cta a {
  transition:
    transform 0.2s,
    box-shadow 0.2s;
}
.cta .primary:hover,
.terminal:hover {
  transform: translateY(-2px);
  box-shadow: 0 4px 32px #8baaff55;
}
#download {
  position: relative;
  background: radial-gradient(
    ellipse 38% 60% at 88% 52%,
    #37477733,
    transparent
  );
}
#download > p {
  max-width: min(63%, 60ch);
}
#download:has(.command):before {
  display: none;
}
#download:before {
  content: '';
  position: absolute;
  inset: 0 0 0 auto;
  width: 34%;
  mask: url('../../apps/ui/icons/three.svg') center/auto 54% no-repeat;
  opacity: 0.72;
  background: radial-gradient(circle, #96bcff 1.6px, transparent 2px) 0 0 / 8px
    8px;
  pointer-events: none;
}
small:before {
  content: '✦';
  color: #fa8fab;
  margin-right: 10px;
}
@media (max-width: 800px) {
  #download:before {
    display: none;
  }
  #download > p {
    max-width: 100%;
  }
}
@media (prefers-reduced-motion: reduce) {
  .terminal,
  .cta a {
    transition: none;
  }
}
.terminal:focus-visible {
  outline: 2px solid var(--accent);
}
a:hover,
button:hover {
  color: white;
  background-color: #ffffff15;
}
.brand:hover,
nav a:hover {
  background: transparent;
}
.moon {
  position: absolute;
  width: clamp(44px, 6vw, 96px);
  aspect-ratio: 1;
  top: 19%;
  right: 12%;
  background: #bcd3ff;
  mask: url('../../apps/ui/icons/crescent.svg') center/contain no-repeat;
  transform: rotate(-15deg);
}
.pitch {
  position: relative;
  text-align: center;
  margin: clamp(42px, 10svh, 160px) auto 0;
  width: 92%;
  padding-bottom: 32svh;
}
.signal {
  margin: auto;
  width: 100%;
  height: 40px;
  justify-content: center;
  gap: 4px;
}
.signal i {
  width: 4px;
  background: var(--red);
  border-radius: 2px;
  animation: voice 2.2s ease-in-out infinite alternate;
  animation-delay: calc(-0.19s * var(--n));
}
@keyframes voice {
  to {
    transform: scaleY(0.45);
  }
}
h1,
h2 {
  letter-spacing: -0.065em;
  line-height: 1.06;
  margin: 20px 0 0;
  font-weight: 720;
}
h1 {
  font-size: clamp(56px, 7.4vw, 116px);
  text-shadow: 0 4px 30px #0c143580;
}
em {
  font-family: Georgia, 'Liberation Serif', serif;
  font-weight: 400;
  font-style: italic;
  font-size: 1.12em;
  letter-spacing: -0.065em;
  color: #b6d0ff;
  background: linear-gradient(115deg, #e8eeff 5%, #a0c1ff 48%, #e5bfff);
  background-clip: text;
  -webkit-text-fill-color: transparent;
  padding-right: 0.08em;
  text-shadow: none;
}
p {
  max-width: 56ch;
  color: #c1cdee;
  font-size: 18px;
  line-height: 1.6;
}
.pitch p {
  max-width: 535px;
  margin: 24px auto 32px;
  font-size: clamp(18px, 1.5vw, 22px);
  text-wrap: balance;
  color: #dae4ff;
}
.cta,
.switch,
.platforms,
footer,
.command div {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.cta {
  justify-content: center;
}
.cta a {
  padding: 0 24px;
  min-height: 54px;
  font-weight: 650;
  gap: 14px;
}
.cta .primary {
  background: #b1caff;
  color: #0a1431;
  border-color: #bdd4ff;
  box-shadow: 0 6px 26px #0d184738;
}
.cta .primary:hover {
  background: #dceaff;
}
main {
  width: min(1100px, 88%);
}
main section {
  padding: 92px 0;
  border-bottom: 1px solid #bcd4ff27;
}
#preview {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6%;
  align-items: center;
}
small {
  font: 600 13px monospace;
  text-transform: uppercase;
  letter-spacing: 0.09em;
  color: var(--accent);
}
h2 {
  font-size: clamp(37px, 4vw, 60px);
  margin-bottom: 32px;
}
.switch,
.platforms {
  gap: 5px;
  margin-block: 22px;
}
button {
  border-radius: 11px;
  font-size: 15px;
  cursor: pointer;
  background: #1b2748;
  color: #cfdbff;
}
button[aria-pressed='true'] {
  background: #abc6ff;
  color: #101a36;
}
.command {
  margin: 25px 0;
}
.command div {
  background: #121d39;
  border: 1px solid #334267;
  border-radius: 15px;
  padding: 10px 12px 10px 18px;
  margin-top: 8px;
  justify-content: space-between;
}
code {
  overflow-wrap: anywhere;
  font-size: 14px;
}
article {
  padding-block: 14px;
}
article a {
  color: var(--accent);
  margin-inline-end: 24px;
  overflow-wrap: anywhere;
}
summary {
  cursor: pointer;
}
footer {
  padding: 28px 0;
  gap: 20px;
}
footer .brand {
  transform: scale(0.78);
  transform-origin: left;
}
@media (max-width: 510px) {
  footer {
    gap: 12px;
    font-size: 14px;
  }
  footer .brand {
    width: 96px;
    transform: none;
  }
  footer .brand i {
    height: 14px;
    width: 10px;
  }
  footer .brand i + i {
    width: 74px;
  }
}
@media (max-width: 365px) {
  .terminal {
    padding: 0 10px;
    font-size: 14px;
  }
  .cta a {
    min-height: 48px;
  }
}
@media (max-width: 800px) {
  #preview {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 32px;
  }
  .signal {
    gap: 2px;
  }
  .moon {
    top: 12%;
    right: 7%;
  }
  h1 em {
    display: block;
  }
  .pitch {
    margin-top: 52px;
    padding-bottom: 260px;
  }
  .hero {
    min-height: 94svh;
  }
  .pitch p {
    max-width: 420px;
  }
  .cta a {
    padding: 0 15px;
  }
  header {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding-block: 16px;
  }
  nav {
    display: none;
  }
  main section {
    padding-block: 56px;
  }
  .switch button {
    font-size: 14px;
    padding-inline: 11px;
  }
}
@media (max-width: 400px) {
  .cta {
    gap: 7px;
  }
  .cta a {
    padding: 0 11px;
    font-size: 14px;
  }
  h1 {
    font-size: 48px;
  }
}
@media (prefers-reduced-motion: reduce) {
  .signal i {
    animation: none;
  }
}
</style>
