import { afterEach, expect, it, vi } from "vitest";
import { defineComponent } from "vue";
import { flushPromises, mount } from "@vue/test-utils";
import { githubFeedback } from "@/api/github-feedback";
import { useGithubFeedback } from "./useGithubFeedback";
vi.mock("@/api/github-feedback",async original=>{const actual=await original<typeof import("@/api/github-feedback")>();return {...actual,githubFeedback:{status:vi.fn(),start:vi.fn(),poll:vi.fn(),cancel:vi.fn(),disconnect:vi.fn(),open:vi.fn()}};});
const status={configured:true,repository:'Fluffy-SC2013/fluffy-open-scp',repositoryUrl:'https://github.com/Fluffy-SC2013/fluffy-open-scp',user:null,version:'0.12.0',os:'windows',arch:'x86_64'};
function setup(){let auth!:ReturnType<typeof useGithubFeedback>;const view=mount(defineComponent({setup(){auth=useGithubFeedback();return()=>null;}}));return {view,auth};}
afterEach(()=>{vi.useRealTimers();vi.resetAllMocks();});
it("polls at provider intervals and exposes only the signed-in identity",async()=>{
 vi.useFakeTimers();vi.mocked(githubFeedback.status).mockResolvedValue(status);vi.mocked(githubFeedback.start).mockResolvedValue({id:1,userCode:'ABCD-1234',verificationUri:'https://github.com/login/device',expiresIn:900,interval:5});vi.mocked(githubFeedback.open).mockResolvedValue();vi.mocked(githubFeedback.poll).mockResolvedValueOnce({status:'pending',retryAfter:10}).mockResolvedValueOnce({status:'authorized',user:{login:'octocat',id:1}});
 const {view,auth}=setup();await flushPromises();await auth.begin();expect(githubFeedback.open).toHaveBeenCalledWith('authorize');await vi.advanceTimersByTimeAsync(4999);expect(githubFeedback.poll).not.toHaveBeenCalled();await vi.advanceTimersByTimeAsync(1);expect(githubFeedback.poll).toHaveBeenCalledTimes(1);await vi.advanceTimersByTimeAsync(9999);expect(githubFeedback.poll).toHaveBeenCalledTimes(1);await vi.advanceTimersByTimeAsync(1);expect(auth.signedIn.value).toBe(true);expect(auth.status.value?.user?.login).toBe('octocat');expect(auth.flow.value).toBeUndefined();view.unmount();expect(vi.getTimerCount()).toBe(0);
});
it("cancels an authorization that completes after navigation without opening a browser",async()=>{
 vi.useFakeTimers();vi.mocked(githubFeedback.status).mockResolvedValue(status);let resolve!:(value:Awaited<ReturnType<typeof githubFeedback.start>>)=>void;vi.mocked(githubFeedback.start).mockImplementation(()=>new Promise(done=>{resolve=done;}));
 const {view,auth}=setup();await flushPromises();const start=auth.begin();await flushPromises();view.unmount();resolve({id:2,userCode:'ABCD-1234',verificationUri:'https://github.com/login/device',expiresIn:900,interval:5});await start;
 expect(githubFeedback.cancel).toHaveBeenCalledWith(2);expect(githubFeedback.open).not.toHaveBeenCalled();expect(vi.getTimerCount()).toBe(0);
});
