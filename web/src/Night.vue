<script setup lang="ts">
import { onMounted, onUnmounted, ref } from 'vue'

const sky = ref<HTMLCanvasElement>()
let observer: ResizeObserver | undefined

// Paint the landscape at a fixed pixel pitch. Only resize repaints the ridgelines.
function draw(canvas: HTMLCanvasElement) {
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  const w = (canvas.width = Math.ceil(canvas.clientWidth / 2))
  const h = (canvas.height = Math.ceil(canvas.clientHeight / 2))
  const water = Math.floor(h * 0.83)
  let seed = 719
  function random() {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0
    return seed / 4294967296
  }
  function rect(
    x: number,
    y: number,
    width: number,
    height: number,
    ink: string,
  ) {
    ctx!.fillStyle = ink
    ctx!.fillRect(
      Math.round(x),
      Math.round(y),
      Math.round(width),
      Math.round(height),
    )
  }
  const base = ctx.createLinearGradient(0, 0, 0, h)
  ;['#0a1024', '#101937', '#20346b', '#4d73c6', '#a09cf2', '#f594b4'].forEach(
    (c, i) => base.addColorStop([0, 0.38, 0.59, 0.72, 0.79, 0.83][i], c),
  )
  ctx.fillStyle = base
  ctx.fillRect(0, 0, w, h)
  // Two curtains of light frame the copy. Vary the length of each pixel column.
  ctx.globalCompositeOperation = 'screen'
  for (let band = 0; band < 2; band++) {
    for (let x = 0; x < w; x++) {
      const t = x / w
      const edge = Math.abs(t - 0.5) * 2
      const foot =
        h *
        (0.38 +
          0.08 * band +
          0.105 * Math.sin(t * 7 + band * 0.7) +
          0.035 * Math.sin(t * 18))
      const top =
        foot -
        h *
          (0.23 +
            0.08 * Math.sin(t * 24) +
            0.05 * Math.cos(x * 0.32) +
            0.045 * random())
      const beam = ctx.createLinearGradient(0, top, 0, foot)
      beam.addColorStop(0, '#4256d400')
      beam.addColorStop(0.72, band ? '#9566fa66' : '#4388ff88')
      beam.addColorStop(0.92, band ? '#fa659c77' : '#7eb6ffaa')
      beam.addColorStop(1, '#755cff00')
      ctx.globalAlpha = edge ** 1.7 * (0.53 + 0.47 * random())
      ctx.fillStyle = beam
      ctx.fillRect(x, top, 1, foot - top)
    }
  }
  ctx.globalCompositeOperation = 'source-over'
  ctx.globalAlpha = 1
  for (let i = 0; i < w * 0.58; i++) {
    const x = random() * w,
      y = random() * water
    ctx.globalAlpha =
      (0.24 + random() * 0.7) * (Math.abs(x / w - 0.5) < 0.22 ? 0.4 : 1)
    rect(x, y, 1, 1, '#d6e4ff')
    if (i % 23 === 0) {
      rect(x - 1, y, 3, 1, '#fff')
      rect(x, y - 2, 1, 5, '#fff')
    }
  }
  ctx.globalAlpha = 1
  for (let i = 0; i < 60; i++) {
    const x = random() * w,
      y = (0.67 + random() * 0.14) * h
    rect(x, y, random() * w * 0.13, 1, '#ffbada55')
    rect(x + 8, y - 2, random() * w * 0.06, 1, '#ffe4ff30')
  }
  for (let j = 0; j < 3; j++) {
    const ridge = []
    let noise = 0
    for (let x = 0; x < w; x++) {
      const t = x / w
      const side = Math.abs(t - 0.5) * 2
      noise = noise * 0.87 + random() * 2 - 1
      const peak =
        Math.abs(Math.sin(14 * t + j * 5)) * 0.06 +
        Math.abs(Math.sin(31 * t + j)) * 0.023
      const y =
        water -
        h *
          (side ** 1.5 * (0.24 - j * 0.03) + (0.025 + peak) * (1 - j * 0.39)) +
        noise
      ridge.push(y)
    }
    for (let x = 0; x < w; x++) {
      const y = ridge[x],
        shade = (ridge[Math.max(0, x - 5)] - y) * (x < w / 2 ? 1 : -1)
      const col = ['#546ec0', '#293e85', '#15285b'][j]
      rect(x, y, 1, water - y + 1, col)
      if (shade < 0)
        rect(
          x,
          y,
          1,
          Math.min(water - y, random() * 6 + Math.abs(shade) * 3),
          ['#8d9eec', '#405ea9', '#203774'][j],
        )
      if (j === 0 && y < water - h * 0.14)
        rect(x, y, 1, random() * 3 + Math.max(0, -shade), '#d6d9ff')
    }
  }
  const lake = ctx.createLinearGradient(0, water, 0, h)
  lake.addColorStop(0, '#627cd0')
  lake.addColorStop(0.4, '#233f83')
  lake.addColorStop(1, '#0c122a')
  ctx.fillStyle = lake
  ctx.fillRect(0, water, w, h - water)
  for (let i = 0; i < w * 2; i++) {
    const x = random() * w,
      y = water + random() * (h - water)
    rect(
      x,
      y,
      random() * 11 + 1,
      1,
      Math.abs(x - w / 2) < random() * w * 0.08 ? '#fda8d5aa' : '#a7baff44',
    )
  }
  function pine(x: number, y: number, size: number, color: string) {
    rect(x - 1, y - size, 2, size, color)
    for (let k = 1; k < size * 0.91; k++) {
      const span =
        1 +
        Math.floor(k * (0.09 + 0.12 * ((k % 8) / 8)) * (0.68 + random() * 0.45))
      rect(x - span, y - size + k, span * 2, 1, color)
    }
  }
  for (const side of [-1, 1]) {
    for (let layer = 0; layer < 3; layer++) {
      const length = w * [0.465, 0.38, 0.26][layer]
      const ink = ['#142451', '#0e1936', '#090f22'][layer]
      for (let i = 0; i < length; i++) {
        const x = side === 1 ? i : w - 1 - i
        const v = 1 - i / length
        const bottom = water + layer * h * 0.062 + Math.sin(i * 0.07) * 1.5
        const y =
          bottom -
          h * (0.18 + 0.02 * layer) * v ** 1.8 +
          Math.sin(i * 0.05 + layer) * 3
        rect(x, y, 1, Math.max(1, bottom - y + 1), ink)
        if (i % 3 === 0)
          pine(x, Math.min(bottom, y + 1), 4 + v * (8 + random() * 19), ink)
        if (layer === 0 && v < 0.54 && v > 0.08 && random() < 0.24)
          rect(x, y - 1, 2, 1, random() > 0.6 ? '#ffa6bc' : '#c9d6ff')
      }
    }
    // A lit boathouse on the near shore, with broken reflections under its windows.
    if (side === -1 && w > 300) {
      const x = Math.round(w * 0.78),
        y = Math.round(water + h * 0.061)
      rect(x - 17, y - 2, 36, 3, '#0a122b')
      rect(x - 11, y - 11, 22, 10, '#0c152b')
      for (let i = 0; i < 9; i++) {
        rect(x - 14 + i, y - 10 - i, 28 - i * 2, 1, '#0b152f')
        rect(x - 14 + i, y - 11 - i, 2, 1, '#89a8ef')
      }
      rect(x + 6, y - 21, 3, 9, '#101b39')
      rect(x - 8, y - 9, 4, 5, '#ff91ac')
      rect(x + 4, y - 9, 4, 5, '#ffbdc8')
      rect(x - 1, y - 7, 3, 6, '#24395b')
      for (let j = 0; j < 7; j++)
        rect(
          x - 8 + (j % 2) * 11 + random() * 3,
          y + 3 + j * 2,
          random() * 6 + 1,
          1,
          '#ff9fba90',
        )
    }
    for (let i = 0; i < 10; i++) {
      const offset = random() * w * 0.16
      pine(
        side === 1 ? offset : w - offset,
        h + 10,
        h * (0.2 + random() * 0.22) * (1 - (offset / w) * 3),
        '#080e20',
      )
    }
  }
}
onMounted(() => {
  const canvas = sky.value!
  observer = new ResizeObserver(() => draw(canvas))
  observer.observe(canvas)
})
onUnmounted(() => observer?.disconnect())
</script>
<template>
  <div aria-hidden="true" class="scene">
    <canvas ref="sky"></canvas>
    <i class="meteor"></i>
    <i
      class="spark"
      v-for="n in 18"
      :key="n"
      :style="{
        left: ((n * 47) % 97) + '%',
        top: ((n * 31) % 62) + 5 + '%',
        animationDelay: -n * 0.71 + 's',
      }"
    ></i>
    <i class="reflection"></i>
  </div>
</template>
<style scoped>
.scene {
  position: absolute;
  inset: 0;
  overflow: hidden;
  pointer-events: none;
  z-index: -1;
}
.meteor {
  position: absolute;
  left: 25%;
  top: 9%;
  width: 96px;
  height: 2px;
  background: linear-gradient(90deg, #fff, #a1c4ff99, transparent);
  transform: rotate(-30deg);
  opacity: 0;
  animation: shoot 11s infinite 1.6s;
}
.spark {
  position: absolute;
  width: 3px;
  height: 3px;
  background: #dbe7ff;
  box-shadow: 0 0 9px #b5d6ff;
  animation: glint 4s infinite alternate;
}
.reflection {
  position: absolute;
  top: 83%;
  height: 16%;
  width: 26%;
  left: 37%;
  background: radial-gradient(ellipse at top, #ff93ce77, transparent 70%);
  mask: repeating-linear-gradient(#000 0 2px, transparent 2px 7px);
  animation: ripple 3s ease-in-out infinite alternate;
}
@keyframes shoot {
  0% {
    opacity: 0;
  }
  2% {
    opacity: 1;
  }
  10%,
  100% {
    transform: rotate(-30deg) translateX(-23vw);
    opacity: 0;
  }
}
@keyframes glint {
  0%,
  45% {
    opacity: 0.08;
  }
  95% {
    opacity: 0.94;
  }
}
@keyframes ripple {
  to {
    transform: translateY(4px) scaleX(0.77);
    opacity: 0.35;
  }
}
@media (prefers-reduced-motion: reduce) {
  .scene i {
    animation: none;
  }
}

canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  image-rendering: pixelated;
  pointer-events: none;
}
</style>
