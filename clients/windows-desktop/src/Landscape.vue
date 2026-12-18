<template>
  <svg viewBox="0 0 680 164" aria-hidden="true" class="landscape">
    <defs>
      <linearGradient id="fog" x2="0" y2="1">
        <stop stop-color="#a8aff7" />
        <stop offset="1" stop-color="#f6f5ff" />
      </linearGradient>
      <linearGradient id="edge">
        <stop stop-color="white" stop-opacity="0" />
        <stop offset=".17" stop-color="white" />
        <stop offset=".83" stop-color="white" />
        <stop offset="1" stop-color="white" stop-opacity="0" />
      </linearGradient>
      <mask id="fade"><rect width="680" height="164" fill="url(#edge)" /></mask>
    </defs>
    <g mask="url(#fade)">
      <circle cx="398" cy="92" r="48" fill="#ffc298" />
      <path
        fill="#e1e4ff"
        d="M0 105 86 74 116 87 135 82 158 93 225 53 280 93 309 84 352 113 399 91 420 102 478 63 528 88 618 55 680 99V152H0Z"
      />
      <path
        fill="url(#fog)"
        d="M0 82 82 98 136 67 177 91 202 88 240 112 270 102 325 122 357 104 409 121 492 83 517 89 562 70 615 91 680 66V150H0Z"
      />
      <path fill="#919bed" d="M0 94 Q100 76 179 114T332 137 Q406 124 484 107 T680 80V150H0Z" />
      <path fill="#616ad7" d="M0 87 Q83 91 159 124T345 145Q454 140 546 106T680 100V149H0Z" />
      <path fill="#3e48b5" d="M0 120Q92 95 180 139L248 149H0ZM680 96Q568 109 520 132T417 149H680Z" />
      <g stroke="#f4f5ff" stroke-width="2"><path d="M0 149H680M67 154H165M182 155H287M480 155H591" /></g>
      <path
        d="M176 109Q325 90 281 56C246 30 240 112 341 58"
        fill="none"
        stroke="#727bd8"
        stroke-width="1.6"
        stroke-dasharray="4 5"
      />
      <g class="plane">
        <path d="M319 37 396 16 357 71 346 49Z" fill="#4850db" />
        <path d="M346 49 396 16 350 55 342 66Z" fill="#c7ccff" />
        <path d="M342 66 350 55 354 63Z" fill="#f99a72" />
      </g>
      <path
        d="M454 46q7 -2 11 4 2 -7 10 -8M484 32q5 0 7 4 2 -5 8 -6M192 34q5 -1 9 4 3 -6 9 -5"
        fill="none"
        stroke="#7479bf"
        stroke-width="1.8"
      />
    </g>
  </svg>
</template>
