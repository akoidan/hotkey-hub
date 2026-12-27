import {Inject, Injectable, Logger} from '@nestjs/common';
import prompts, {PromptObject} from 'prompts';
import {AsyncLocalStorage} from 'async_hooks';
import {ABORT_CONTROLLER, ASYNC_PROVIDER, COMB_KEY} from '@/asyncstore/async-storage-const';
import {PROCESS_TOKEN} from '@/local/local-model';

/**
 * Shows a prompt in this app's CLI. The prompt is closed when the current combination is aborted.
 * Throws if the user cancels it or the combination is aborted.
 * Only one prompt can be shown at a time: all prompts share stdin/stdout,
 * so a command asking for a prompt while another one is shown is aborted.
 */
@Injectable()
export class PromptService {
  private activeCombKey: string | null = null;

  constructor(
    private readonly logger: Logger,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
    @Inject(PROCESS_TOKEN)
    private readonly process: NodeJS.Process,
  ) {
  }

  async ask(question: PromptObject): Promise<Record<string, unknown>> {
    const controller: AbortController = this.asyncLocalStorage.getStore()!.get(ABORT_CONTROLLER) as AbortController;
    const combKey = this.asyncLocalStorage.getStore()!.get(COMB_KEY) as string;
    if (this.activeCombKey !== null) {
      throw Error(`Aborting current operation ${combKey}, since prompt from ${this.activeCombKey} is already in progress`);
    }
    this.activeCombKey = combKey;

    const abortHandler = (): void => {
      this.logger.debug(`Aborting prompt ${combKey}`);
      this.process.stdin.emit('keypress', '', {name: 'abort'});
    };

    controller.signal.addEventListener('abort', abortHandler, {once: true});
    try {
      let stop = false;
      const promptIn: PromptObject = {
        ...question,
        stdin: this.process.stdin,
        stdout: this.process.stdout,
        onState: ({aborted}: { aborted: boolean }) => {
          stop = aborted;
        },
      };
      const res = await prompts(promptIn, {
        onCancel: () => {
          this.logger.debug(`On cancel called for prompt ${combKey}`);
          stop = true;
        },
      });
      if (stop) {
        throw Error(`Aborting current operation ${combKey}`);
      }
      return res;
    } finally {
      controller.signal.removeEventListener('abort', abortHandler);
      this.activeCombKey = null;
    }
  }
}
