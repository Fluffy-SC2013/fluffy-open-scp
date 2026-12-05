import { afterEach, expect, it, vi } from "vitest";
import { flushPromises, mount } from "@vue/test-utils";
import Feedback from "./index.vue";
import { githubFeedback } from "@/api/github-feedback";
import { i18n } from "@/locales";
vi.mock("@/api/github-feedback",async original=>{const actual=await original<typeof import("@/api/github-feedback")>();return {...actual,githubFeedback:{status:vi.fn(),start:vi.fn(),poll:vi.fn(),cancel:vi.fn(),disconnect:vi.fn(),open:vi.fn(),create:vi.fn()}};});
const status={configured:true,repository:'Fluffy-SC2013/fluffy-open-scp',repositoryUrl:'https://github.com/Fluffy-SC2013/fluffy-open-scp',user:{login:'octocat',id:1},version:'0.12.0',os:'windows',arch:'x86_64'};
function setup(){vi.mocked(githubFeedback.status).mockResolvedValue(status);return mount(Feedback,{global:{plugins:[i18n],stubs:{FMarkdown:{props:['source'],template:'<pre class="markdown-preview">{{source}}</pre>'}}}});}
afterEach(()=>{vi.resetAllMocks();i18n.global.locale.value='zh-CN';});
it("submits the visible preview once and opens the returned issue without clearing content early",async()=>{
 const view=setup();await flushPromises();await view.get('input').setValue('  Camera preview issue  ');await view.findAll('textarea')[0]!.setValue('The preview does not update.');await view.findAll('textarea')[1]!.setValue('1. Open a camera project');
 let finish!:(value:{number:number;url:string})=>void;vi.mocked(githubFeedback.create).mockImplementation(()=>new Promise(resolve=>{finish=resolve;}));
 const preview=view.get('.markdown-preview').text();await view.get('form').trigger('submit');await view.get('form').trigger('submit');expect(githubFeedback.create).toHaveBeenCalledTimes(1);expect(githubFeedback.create).toHaveBeenCalledWith({title:'Camera preview issue',body:preview,retryUncertain:false});
 expect(view.get('input').attributes('disabled')).toBeDefined();finish({number:42,url:'https://github.com/Fluffy-SC2013/fluffy-open-scp/issues/42'});await flushPromises();expect(view.text()).toContain('#42');expect(view.find('form').exists()).toBe(false);await view.findAll('button').find(button=>button.text()==='打开 Issue')!.trigger('click');expect(githubFeedback.open).toHaveBeenCalledWith('issue',42);view.unmount();
});
it("retains a failed draft and requires an explicit retry for an uncertain submission",async()=>{
 const view=setup();await flushPromises();await view.get('input').setValue('A problem');await view.findAll('textarea')[0]!.setValue('Description');vi.mocked(githubFeedback.create).mockRejectedValueOnce({code:'github_submission_unknown',message:'do not render raw server data'}).mockResolvedValueOnce({number:43,url:'https://github.com/Fluffy-SC2013/fluffy-open-scp/issues/43'});
 await view.get('form').trigger('submit');await flushPromises();expect((view.get('input').element as HTMLInputElement).value).toBe('A problem');expect(view.get('[role=alert]').text()).toContain('无法确认');expect(view.text()).not.toContain('raw server data');expect(view.findAll('button').some(button=>button.text()==='确认未创建，重新提交')).toBe(true);
 await view.get('form').trigger('submit');await flushPromises();expect(githubFeedback.create).toHaveBeenLastCalledWith(expect.objectContaining({retryUncertain:true}));view.unmount();
});
it("updates active labels and preview when language changes",async()=>{
 const view=setup();await flushPromises();await view.get('input').setValue('Test');await view.findAll('textarea')[0]!.setValue('Details');i18n.global.locale.value='en-US';await flushPromises();expect(view.text()).toContain('Submission preview');expect(view.get('.markdown-preview').text()).toContain('Bug report');expect(view.find('input[type=checkbox]').exists()).toBe(false);expect(view.find('[role=switch]').exists()).toBe(true);view.unmount();
});
