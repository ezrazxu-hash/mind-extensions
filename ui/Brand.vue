<template>
  <div class="brand">
    <svg viewBox="0 0 36 36">
      <rect width="36" height="36" rx="11" fill="#106f60" />
      <path d="M7 18Q18 18 18 29Q7 29 7 18" fill="#95e4bd" />
      <path d="M13 17Q14 6 29 7Q28 22 19 23L24 13L17 19Z" fill="white" />
    </svg>
    拾念
    <small>个人空间</small>
  </div>
  <slot />
  <svg class="scape" viewBox="0 0 240 112" aria-hidden="true">
    <circle cx="159" cy="41" r="19" fill="#f3d6a1" />
    <path fill="#dcece4" d="M0 78Q28 70 65 44T159 59T240 33V112H0" />
    <path fill="#c6dfd5" d="M0 45Q50 60 81 79T185 66T240 47V112H0" />
    <path fill="#a2cbbf" d="M0 69Q35 57 106 89T240 75V112H0" />
    <path fill="#79afa1" d="M0 78Q40 76 87 99T240 86V112H0" />
    <path stroke="#628f84" fill="none" d="M65 24l6 3 6-5m10 10 4 2 5-4" />
  </svg>
</template>
