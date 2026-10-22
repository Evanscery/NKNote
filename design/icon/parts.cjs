// Hand-authored diary icon. Book drawn in local coords centred on (0,0), ~400x560.
const defs = `
  <linearGradient id="bg" x1="0" y1="0" x2="0.35" y2="1">
    <stop offset="0" stop-color="#dc8a3a"/>
    <stop offset="0.55" stop-color="#bf5f12"/>
    <stop offset="1" stop-color="#9c4508"/>
  </linearGradient>
  <radialGradient id="glow" cx="0.28" cy="0.18" r="0.75">
    <stop offset="0" stop-color="#fff3dc" stop-opacity="0.38"/>
    <stop offset="1" stop-color="#fff3dc" stop-opacity="0"/>
  </radialGradient>
  <linearGradient id="cover" x1="0" y1="0" x2="0.25" y2="1">
    <stop offset="0" stop-color="#fffbf3"/>
    <stop offset="1" stop-color="#f3e7d2"/>
  </linearGradient>
  <linearGradient id="spine" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#e3d2b3"/>
    <stop offset="1" stop-color="#efe3cc"/>
  </linearGradient>
  <linearGradient id="band" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#a94c0b"/>
    <stop offset="0.5" stop-color="#c66816"/>
    <stop offset="1" stop-color="#a94c0b"/>
  </linearGradient>
  <linearGradient id="ribbon" x1="0" y1="0" x2="1" y2="0">
    <stop offset="0" stop-color="#7c2410"/>
    <stop offset="1" stop-color="#9a3418"/>
  </linearGradient>
  <linearGradient id="moon" x1="0" y1="0" x2="1" y2="1">
    <stop offset="0" stop-color="#d27a2a"/>
    <stop offset="1" stop-color="#b0520c"/>
  </linearGradient>
  <filter id="soft" x="-30%" y="-30%" width="160%" height="160%">
    <feGaussianBlur stdDeviation="22"/>
  </filter>
  <mask id="crescent" maskUnits="userSpaceOnUse" x="-200" y="-200" width="400" height="400">
    <circle cx="0" cy="0" r="66" fill="#fff"/>
    <circle cx="30" cy="-22" r="58" fill="#000"/>
  </mask>`;

// 4-point sparkle with concave sides
const star = (x, y, r) =>
  `<path d="M${x} ${y - r}C${x + r * 0.16} ${y - r * 0.16} ${x + r * 0.16} ${y - r * 0.16} ${x + r} ${y}C${x + r * 0.16} ${y + r * 0.16} ${x + r * 0.16} ${y + r * 0.16} ${x} ${y + r}C${x - r * 0.16} ${y + r * 0.16} ${x - r * 0.16} ${y + r * 0.16} ${x - r} ${y}C${x - r * 0.16} ${y - r * 0.16} ${x - r * 0.16} ${y - r * 0.16} ${x} ${y - r}Z"`;

// cover outline: spine side tighter radius, fore-edge rounder
const coverPath = "M-170 -250H156a36 36 0 0 1 36 36V214a36 36 0 0 1-36 36H-170a20 20 0 0 1-20-20V-230a20 20 0 0 1 20-20Z";

const book = (shadow = true) => `
  ${shadow ? `<rect x="-182" y="-214" width="392" height="500" rx="40" fill="#5c2200" opacity="0.42" filter="url(#soft)"/>` : ""}
  <!-- page block peeking out on the fore-edge -->
  <rect x="-176" y="-236" width="384" height="472" rx="36" fill="#ecdec3"/>
  <path d="M196 -200V200M202 -188V188" stroke="#dcc8a5" stroke-width="3.5" stroke-linecap="round"/>
  <!-- ribbon bookmark -->
  <path d="M-62 200H-24V330L-43 309L-62 330Z" fill="url(#ribbon)"/>
  <!-- cover -->
  <path d="${coverPath}" fill="url(#cover)" stroke="#e0cfae" stroke-width="3"/>
  <path d="M-170 -250H-134V250H-170a20 20 0 0 1-20-20V-230a20 20 0 0 1 20-20Z" fill="url(#spine)"/>
  <path d="M-134 -250V250" stroke="#dcc9a7" stroke-width="3"/>
  <path d="M-114 -222V222" stroke="#dccaa9" stroke-width="4" stroke-dasharray="15 13" stroke-linecap="round"/>
  <!-- elastic band -->
  <rect x="118" y="-250" width="26" height="500" fill="url(#band)"/>
  <path d="M116 -250V250" stroke="#7a3306" stroke-opacity="0.12" stroke-width="4"/>
  <!-- emblem: crescent + sparkles -->
  <g transform="translate(-4 -43)" opacity="0.9">
    <rect x="-200" y="-200" width="400" height="400" fill="#fff" mask="url(#crescent)"/>
  </g>
  <g transform="translate(-4 -46)">
    <rect x="-200" y="-200" width="400" height="400" fill="url(#moon)" mask="url(#crescent)"/>
    ${star(54, -50, 24)} fill="#c76a1a"/>
    ${star(80, 6, 12)} fill="#d68a45"/>
  </g>
  <!-- title label -->
  <path d="M-62 92H52M-40 128H30" stroke="#e2d1b2" stroke-width="11" stroke-linecap="round"/>`;

// Single-colour silhouette for Android 13 themed icons
const mono = `
  <mask id="mono" maskUnits="userSpaceOnUse" x="-300" y="-300" width="600" height="700">
    <path d="${coverPath}" fill="#fff"/>
    <path d="M-62 200H-24V330L-43 309L-62 330Z" fill="#fff"/>
    <path d="M-134 -250V250" stroke="#000" stroke-width="10"/>
    <rect x="112" y="-250" width="10" height="500" fill="#000"/>
    <g transform="translate(-4 -46)">
      <circle r="66" fill="#000"/><circle cx="30" cy="-22" r="58" fill="#fff"/>
      ${star(54, -50, 24)} fill="#000"/>
    </g>
  </mask>`;

module.exports = { defs, book, mono };
