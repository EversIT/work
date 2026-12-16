<script setup lang="ts">
/**
 * "Where do you want to start?" on the home page: one card for each kind of reader. The links are the entry
 * points, so a person who only wants to use work never has to read about Kubernetes, and the other way round.
 */
import { withBase } from 'vitepress';

type Path = {
  id: string;
  title: string;
  who: string;
  text: string;
  links: { text: string; to: string }[];
  icon: string[];
};

const paths: Path[] = [
  {
    id: 'use',
    title: 'Use work',
    who: 'For the people who work in it',
    text: 'Plan with boards, backlog and sprints, write a wiki, answer requests and let automations do the routine.',
    links: [
      { text: 'Get started in 15 minutes', to: '/getting-started' },
      { text: 'Boards, backlog and sprints', to: '/projects' },
      { text: 'Searching with queries', to: '/queries' },
      { text: 'Your account', to: '/account' },
    ],
    // a check inside a rounded square
    icon: ['M4 4h16v16H4z', 'M8 12.5l2.7 2.7L16 9.5'],
  },
  {
    id: 'run',
    title: 'Run work',
    who: 'For the people who install and look after it',
    text: 'Install with Docker or on Kubernetes, configure sign-in and mail, back up, upgrade and understand what leaves your server.',
    links: [
      { text: 'Install with Docker', to: '/install' },
      { text: 'Run on Kubernetes', to: '/kubernetes' },
      { text: 'Upgrade and backup', to: '/operate' },
      { text: 'How work works', to: '/how-it-works' },
    ],
    // a server
    icon: ['M4 5h16v5H4z', 'M4 14h16v5H4z', 'M8 7.5h.01', 'M8 16.5h.01'],
  },
  {
    id: 'build',
    title: 'Build on work',
    who: 'For the people who connect and extend it',
    text: 'Call the REST API, connect an AI assistant, or write an app that lives inside work and publish it in a marketplace.',
    links: [
      { text: 'Using the API', to: '/api' },
      { text: 'Build an app', to: '/build-apps' },
      { text: 'Apps and the marketplace', to: '/apps' },
      { text: 'Architecture', to: '/ARCHITECTURE' },
    ],
    // angle brackets
    icon: ['M9 8l-4 4 4 4', 'M15 8l4 4-4 4', 'M13.5 6l-3 12'],
  },
];
</script>

<template>
  <section class="paths" aria-labelledby="paths-title">
    <h2 id="paths-title" class="paths-title">Where do you want to start?</h2>
    <div class="paths-grid">
      <article v-for="p in paths" :key="p.id" class="path" :data-path="p.id">
        <svg
          class="path-icon"
          viewBox="0 0 24 24"
          fill="none"
          stroke="currentColor"
          stroke-width="1.7"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
        >
          <path v-for="d in p.icon" :key="d" :d="d" />
        </svg>
        <h3 class="path-title">{{ p.title }}</h3>
        <p class="path-who">{{ p.who }}</p>
        <p class="path-text">{{ p.text }}</p>
        <ul class="path-links">
          <li v-for="l in p.links" :key="l.to">
            <a :href="withBase(l.to)">{{ l.text }}</a>
          </li>
        </ul>
      </article>
    </div>
  </section>
</template>

<style scoped>
.paths {
  max-width: 1152px;
  margin: 0 auto;
  padding: 8px 24px 32px;
}
@media (min-width: 640px) {
  .paths {
    padding: 8px 48px 32px;
  }
}
@media (min-width: 960px) {
  .paths {
    padding: 8px 64px 32px;
  }
}
.paths-title {
  margin: 0 0 20px;
  font-size: 22px;
  font-weight: 650;
  letter-spacing: -0.015em;
  text-align: center;
}
.paths-grid {
  display: grid;
  gap: 16px;
  grid-template-columns: 1fr;
}
@media (min-width: 860px) {
  .paths-grid {
    grid-template-columns: repeat(3, 1fr);
  }
}
.path {
  display: flex;
  flex-direction: column;
  padding: 24px;
  border: 1px solid var(--vp-c-divider);
  border-radius: 16px;
  background: var(--vp-c-bg-soft);
  transition:
    border-color 0.2s,
    transform 0.2s,
    box-shadow 0.2s;
}
.path:hover {
  border-color: var(--vp-c-brand-1);
  transform: translateY(-2px);
  box-shadow: 0 14px 32px -16px rgb(9 30 66 / 0.35);
}
.path-icon {
  width: 36px;
  height: 36px;
  padding: 8px;
  border-radius: 10px;
  color: var(--vp-c-brand-1);
  background: var(--vp-c-brand-soft);
}
.path-title {
  margin: 16px 0 2px;
  font-size: 19px;
  font-weight: 650;
  letter-spacing: -0.01em;
}
.path-who {
  margin: 0 0 10px;
  font-size: 13px;
  font-weight: 600;
  color: var(--vp-c-brand-1);
}
.path-text {
  margin: 0 0 14px;
  font-size: 14.5px;
  line-height: 1.6;
  color: var(--vp-c-text-2);
}
.path-links {
  margin: auto 0 0;
  padding: 12px 0 0;
  list-style: none;
  border-top: 1px solid var(--vp-c-divider);
}
.path-links li {
  margin: 0;
}
.path-links a {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 0;
  font-size: 14px;
  font-weight: 500;
  color: var(--vp-c-text-1);
  text-decoration: none;
}
.path-links a::after {
  content: '→';
  color: var(--vp-c-text-3);
  transition:
    transform 0.2s,
    color 0.2s;
}
.path-links a:hover {
  color: var(--vp-c-brand-1);
}
.path-links a:hover::after {
  color: var(--vp-c-brand-1);
  transform: translateX(3px);
}
</style>
