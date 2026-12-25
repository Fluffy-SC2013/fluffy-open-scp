import { expect, it } from "vitest";
import { i18n } from "@/locales";
import { emptyFeedback, issueBody } from "./feedbackDraft";
import { navigationGroups } from "@/router/registry";
it("uses the visible locale and includes only explicitly selected environment data",()=>{
 const previous=i18n.global.locale.value;const draft={...emptyFeedback(),title:"A title",description:"Description",steps:"1. Open a project"};
 try {
  i18n.global.locale.value="zh-CN";const zh=issueBody(draft,{version:"0.12.0",os:"windows",arch:"x86_64"},i18n.global.t);expect(zh).toContain("## 问题反馈");expect(zh).toContain("1. Open a project");expect(zh).toContain("OpenSCP: 0.12.0");
  i18n.global.locale.value="en-US";expect(issueBody(draft,undefined,i18n.global.t)).toContain("## Bug report");
  const body=issueBody({...draft,kind:"feature",includeEnvironment:false},{version:"private-version",os:"windows",arch:"x86_64"},i18n.global.t);expect(body).not.toContain("private-version");expect(body).not.toContain("Open a project");
 }finally{i18n.global.locale.value=previous;}
});
it("places feedback in its own final support group without replacing the showcase namespace",()=>{
 const group=navigationGroups.at(-1)!;expect(group.key).toBe("navigation.support");expect(group.items).toContainEqual(expect.objectContaining({key:"feedback",path:"/feedback",titleKey:"navigation.githubFeedback"}));
 expect(i18n.global.te('githubFeedback.title','zh-CN')).toBe(true);expect(i18n.global.te('githubFeedback.title','en-US')).toBe(true);
});
