import { createApp } from 'vue'
import './style.css'
import Home from './Home.vue'

if (/^\/(rankings|benchmark)\/?$/.test(location.pathname)) {
  import('./App.vue').then(({ default: board }) => createApp(board).mount('#app'))
} else {
  createApp(Home).mount('#app')
}
