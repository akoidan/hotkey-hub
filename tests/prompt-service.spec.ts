import {Logger} from '@nestjs/common';
import {AsyncLocalStorage} from 'async_hooks';
import prompts from 'prompts';
import {PromptService} from '../src/local/prompt.service';
import {ABORT_CONTROLLER, COMB_KEY} from '../src/asyncstore/async-storage-const';

jest.mock('prompts');

const promptsMock = prompts as unknown as jest.Mock;

describe('PromptService', () => {
  let storage: AsyncLocalStorage<Map<string, any>>;
  let service: PromptService;

  function runIn<T>(combKey: string, fn: () => Promise<T>): Promise<T> {
    return storage.run(new Map<string, any>([
      [ABORT_CONTROLLER, new AbortController()],
      [COMB_KEY, combKey],
    ]), fn);
  }

  beforeEach(() => {
    promptsMock.mockReset();
    storage = new AsyncLocalStorage();
    const fakeProcess = {stdin: {emit: jest.fn()}, stdout: {}} as unknown as NodeJS.Process;
    service = new PromptService(new Logger(), storage, fakeProcess);
  });

  it('should abort second prompt while first is in progress', async() => {
    let answerFirst: (v: Record<string, unknown>) => void = null!;
    promptsMock.mockImplementationOnce(() => new Promise(resolve => {
      answerFirst = resolve;
    }));

    const first = runIn('alt+end-1', () => service.ask({type: 'text', name: 'a'}));
    await expect(runIn('alt+end-2', () => service.ask({type: 'text', name: 'a'})))
      .rejects.toThrow('prompt from alt+end-1 is already in progress');

    answerFirst({a: 'ok'});
    await expect(first).resolves.toEqual({a: 'ok'});
    expect(promptsMock).toHaveBeenCalledTimes(1);
  });

  it('should allow new prompt after previous one was cancelled', async() => {
    promptsMock.mockImplementationOnce((_q: unknown, opts: { onCancel: () => void }) => {
      opts.onCancel();
      return Promise.resolve({});
    });
    await expect(runIn('c1', () => service.ask({type: 'text', name: 'a'}))).rejects.toThrow('Aborting current operation c1');

    promptsMock.mockResolvedValueOnce({a: 'second'});
    await expect(runIn('c2', () => service.ask({type: 'text', name: 'a'}))).resolves.toEqual({a: 'second'});
  });
});
