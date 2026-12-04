import { createApp } from 'vue';
import App from './App.vue';
import { tooltipDirective } from './directives/tooltip';
import './styles/tokens.css';
import './styles/icons.css';
import './styles/components.css';

createApp(App).directive('tip', tooltipDirective).mount('#app');
