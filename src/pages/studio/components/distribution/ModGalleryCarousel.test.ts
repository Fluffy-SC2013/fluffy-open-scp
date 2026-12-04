import { mount } from "@vue/test-utils";
import { createI18n } from "vue-i18n";
import { expect, it } from "vitest";
import ModGalleryCarousel from "./ModGalleryCarousel.vue";
import { distributionZh, distributionEn } from "@/locales/distribution";
import type { GalleryImage } from "@/api/distribution";
it("switches one image at a time, wraps, preserves captions and selected identity when reordering, and handles removal", async () => {
  const images: GalleryImage[] = [
    { path: "a", caption: { "en-US": "First" } },
    { path: "b", caption: { "en-US": "Second" } },
    { path: "c" },
  ];
  const i18n = createI18n({
    legacy: false,
    locale: "en-US",
    messages: {
      "en-US": { distribution: distributionEn },
      "zh-CN": { distribution: distributionZh },
    },
  });
  const wrapper = mount(ModGalleryCarousel, {
    props: {
      images,
      previews: { a: "first.png", b: "second.png", c: "third.png" },
      onUpdate: (images: GalleryImage[]) => {
        void wrapper.setProps({ images });
      },
    },
    global: { plugins: [i18n] },
  });
  const src = () => wrapper.get(".gallery-stage img").attributes("src");
  expect(src()).toBe("first.png");
  await wrapper.get('[aria-label="Next image"]').trigger("click");
  expect(src()).toBe("second.png");
  expect((wrapper.findAll("input")[1]!.element as HTMLInputElement).value).toBe(
    "Second",
  );
  await wrapper.findAll("input")[1]!.setValue("Updated");
  await wrapper.get('[aria-label="Move image 2 earlier"]').trigger("click");
  expect(src()).toBe("second.png");
  expect(wrapper.props("images")[0]?.caption?.["en-US"]).toBe("Updated");
  expect(images[1]?.caption?.["en-US"]).toBe("Second");
  await wrapper.get(".gallery-stage").trigger("keydown", { key: "ArrowLeft" });
  expect(src()).toBe("third.png");
  await wrapper.get("input").trigger("keydown", { key: "ArrowRight" });
  expect(src()).toBe("third.png");
  await wrapper.get('[aria-label="Remove image 3"]').trigger("click");
  expect(src()).toBe("first.png");
  await wrapper.get('[aria-label="Show image 1"]').trigger("click");
  expect(src()).toBe("second.png");
  i18n.global.locale.value = "zh-CN";
  await wrapper.vm.$nextTick();
  expect(wrapper.find('[aria-label="下一张图片"]').exists()).toBe(true);
  await wrapper.get('[aria-label="移除图片 1"]').trigger("click");
  expect(
    wrapper.get('[aria-label="下一张图片"]').attributes("disabled"),
  ).toBeDefined();
  await wrapper.get('[aria-label="移除图片 1"]').trigger("click");
  expect(wrapper.find(".gallery").exists()).toBe(false);
  wrapper.unmount();
});
