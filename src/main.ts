import { createApp } from 'vue';
import App from './App.vue';
import { tooltipDirective } from './directives/tooltip';
import './styles/tokens.css';
import './styles/icons.css';
import './styles/components.css';

// 桌面应用不提供浏览器菜单：屏蔽 WebView 默认右键菜单（含输入框/链接菜单）。
window.addEventListener('contextmenu', (event) => {
  event.preventDefault();
});

createApp(App).directive('tip', tooltipDirective).mount('#app');
