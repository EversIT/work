import DefaultTheme from 'vitepress/theme';
import type { Theme } from 'vitepress';
import { h } from 'vue';
import EnvGenerator from './EnvGenerator.vue';
import PathCards from './PathCards.vue';
import './custom.css';

export default {
  extends: DefaultTheme,
  // The home page offers one way in for each kind of reader, right below the hero.
  Layout: () =>
    h(DefaultTheme.Layout, null, {
      'home-hero-after': () => h(PathCards),
    }),
  enhanceApp({ app }) {
    // Used in the markdown as <EnvGenerator />.
    app.component('EnvGenerator', EnvGenerator);
  },
} satisfies Theme;
