import { createApp, nextTick } from "vue";
import { createPinia } from "pinia";
import { CalendarDays } from "lucide-vue-next";
import { registerIcons } from "@/lib/icons";
import { appConfig } from "./config/app";
import { appEnv } from "./config/env";
import { i18n } from "./locales";
import App from "./App.vue";
import router from "./router";
import { useAppStore } from "./stores/app";
import { createPermissionPlugin } from "./directives";

import "./styles/main.css";

registerIcons({ CalendarDays });

if (typeof window !== "undefined") {
  document.addEventListener("contextmenu", (event) => {
    if (
      "__TAURI_INTERNALS__" in window &&
      !(event.target as Element | null)?.closest("[data-allow-context-menu]")
    ) {
      event.preventDefault();
    }
  });
}

const pinia = createPinia();

router.afterEach((to) => {
  const app = useAppStore(pinia);
  if (!app.documentTitle) return;
  const titleKey = to.meta.titleKey as string | undefined;
  const pageTitle = titleKey ? i18n.global.t(titleKey) : "";
  const suffix = appEnv.title || appConfig.name;
  document.title = pageTitle ? `${pageTitle} · ${suffix}` : suffix;
});

createApp(App)
  .use(pinia)
  .use(router)
  .use(i18n)
  .use(createPermissionPlugin(appConfig.permission))
  .mount("#app");

// Presentation only: dismiss once the initial lazy route has rendered.
void router.isReady().then(async () => {
  await nextTick();
  const splash = document.getElementById("app-startup");
  if (!splash) return;
  // A fast route can finish before the final letter appears.
  const letters = splash.getAnimations({ subtree: true });
  await Promise.allSettled(letters.map((animation) => animation.finished));
  requestAnimationFrame(() => requestAnimationFrame(() => {
    splash.classList.add("is-ready");
    splash.addEventListener("transitionend", () => splash.remove(), {
      once: true,
    });
    // Reduced-motion has no transitionend event.
    window.setTimeout(() => splash.remove(), 350);
  }));
});
