import { mount, flushPromises } from "@vue/test-utils";
import { createPinia } from "pinia";
import { beforeEach, expect, it, vi } from "vitest";
import WindowControls from "./WindowControls.vue";
import Navbar from "./Navbar.vue";
import { i18n } from "@/locales";
const mocks = vi.hoisted(() => ({
  desktop: vi.fn(),
  minimize: vi.fn(),
  toggleMaximize: vi.fn(),
  close: vi.fn(),
  isMaximized: vi.fn(),
  onResized: vi.fn(),
  stop: vi.fn(),
  error: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", async () => ({
  ...(await vi.importActual("@tauri-apps/api/core")),
  isTauri: mocks.desktop,
}));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => mocks }));
vi.mock("@/composables/useToast", () => ({
  useToast: () => ({ error: mocks.error }),
}));
beforeEach(() => {
  vi.clearAllMocks();
  mocks.desktop.mockReturnValue(true);
  mocks.isMaximized.mockResolvedValue(false);
  mocks.onResized.mockResolvedValue(mocks.stop);
  mocks.minimize.mockResolvedValue(undefined);
  mocks.toggleMaximize.mockResolvedValue(undefined);
  mocks.close.mockResolvedValue(undefined);
  i18n.global.locale.value = "zh-CN";
});
it("operates native controls, follows externally changed maximization and locale, and releases listeners", async () => {
  const wrapper = mount(WindowControls, { global: { plugins: [i18n] } });
  await flushPromises();
  await wrapper.get('[aria-label="最小化窗口"]').trigger("click");
  await flushPromises();
  expect(mocks.minimize).toHaveBeenCalledOnce();
  mocks.isMaximized.mockResolvedValue(true);
  await wrapper.get('[aria-label="最大化窗口"]').trigger("click");
  await flushPromises();
  expect(mocks.toggleMaximize).toHaveBeenCalledOnce();
  expect(wrapper.find('[aria-label="还原窗口"]').exists()).toBe(true);
  mocks.isMaximized.mockResolvedValue(false);
  mocks.onResized.mock.calls[0]![0]();
  await flushPromises();
  expect(wrapper.find('[aria-label="最大化窗口"]').exists()).toBe(true);
  i18n.global.locale.value = "en-US";
  await flushPromises();
  await wrapper.get('[aria-label="Close window"]').trigger("click");
  await flushPromises();
  expect(mocks.close).toHaveBeenCalledOnce();
  wrapper.unmount();
  expect(mocks.stop).toHaveBeenCalledOnce();
});
it("keeps window controls interactive when a native action fails and hides them in browsers", async () => {
  mocks.minimize.mockRejectedValueOnce(new Error("denied"));
  const wrapper = mount(WindowControls, { global: { plugins: [i18n] } });
  await flushPromises();
  await wrapper.get('[aria-label="最小化窗口"]').trigger("click");
  await flushPromises();
  expect(mocks.error).toHaveBeenCalledWith("窗口操作未完成，请重试。");
  expect(wrapper.get("button").attributes("disabled")).toBeUndefined();
  wrapper.unmount();
  mocks.desktop.mockReturnValue(false);
  const browser = mount(WindowControls, { global: { plugins: [i18n] } });
  expect(browser.find("button").exists()).toBe(false);
  browser.unmount();
});
it("reserves header drag space without marking action buttons or navigation links as draggable", async () => {
  const wrapper = mount(Navbar, {
    props: {
      title: "OpenSCP",
      currentPage: "Project",
      collapsed: false,
      dark: true,
      locale: "zh-CN",
      headerActions: {
        search: true,
        language: true,
        theme: true,
        notifications: false,
        fullscreen: false,
        settings: true,
        account: false,
        uploadCenter: false,
      },
    },
    global: {
      plugins: [createPinia(), i18n],
      stubs: { RouterLink: { template: "<a><slot /></a>" } },
    },
  });
  await flushPromises();
  expect(
    wrapper.get(".navbar-drag-space").attributes("data-tauri-drag-region"),
  ).toBe("");
  expect(
    wrapper.findAll(
      "button[data-tauri-drag-region], a[data-tauri-drag-region]",
    ),
  ).toHaveLength(0);
  await wrapper.get('[aria-label="搜索"]').trigger("click");
  expect(wrapper.emitted("openSearch")).toHaveLength(1);
  expect(mocks.minimize).not.toHaveBeenCalled();
  wrapper.unmount();
});
