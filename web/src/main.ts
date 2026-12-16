import { mount } from 'svelte';
import { registerSW } from 'virtual:pwa-register';
import './app.css';
import App from './App.svelte';

// The desktop app ships its own copy of the UI; only the web version needs a service worker.
if (!('__TAURI_INTERNALS__' in window)) registerSW({ immediate: true });

mount(App, { target: document.getElementById('app')! });
