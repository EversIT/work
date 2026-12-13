import DefaultTheme from 'vitepress/theme';
import type { Theme } from 'vitepress';
import EnvGenerator from './EnvGenerator.vue';
import './custom.css';

export default {
  extends: DefaultTheme,
  enhanceApp({ app }) {
    // Used in the markdown as <EnvGenerator />.
    app.component('EnvGenerator', EnvGenerator);
  },
} satisfies Theme;
