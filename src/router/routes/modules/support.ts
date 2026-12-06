import type { RouteModule } from "@/router/types";
export default { routes: [{ name: "feedback", path: "feedback", component: () => import("@/pages/feedback/index.vue"), meta: { titleKey: "navigation.githubFeedback", icon: "feedback", groupKey: "navigation.support", order: 1 } }] } satisfies RouteModule;
