import {Inject, Injectable, Logger} from '@nestjs/common';
import {ABORT_CONTROLLER, ASYNC_PROVIDER, COMB_KEY} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';
import {SET_TIMEOUT_TOKEN} from '@/local/local-model';

@Injectable()
export class DelayService {
  constructor(
    private readonly logger: Logger,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
    @Inject(SET_TIMEOUT_TOKEN)
    private readonly setTimeoutLocal: typeof setTimeout,
  ) {
  }

  // Sleeps for the given time, a stopped combination (pausable/restart) interrupts the sleep
  public async awaitDelay(delay: number): Promise<void> {
    if (!delay) {
      return;
    }
    const controller: AbortController = this.asyncLocalStorage.getStore()!.get(ABORT_CONTROLLER) as AbortController;
    const combKey  = this.asyncLocalStorage.getStore()!.get(COMB_KEY) as string;
    this.logger.debug(`Sleeping for ${delay}ms`);
    return new Promise<void>((resolve, reject) => {
      const id = this.setTimeoutLocal(() => {
        this.logger.verbose(`Sleep ${delay}ms done`);
        // eslint-disable-next-line @typescript-eslint/no-use-before-define
        controller.signal.removeEventListener('abort', abortHandler);
        resolve();
      }, delay);
      // eslint-disable-next-line
      this.logger.verbose(`Added delay sleep timeout #${id} for ${delay}ms`);

      const abortHandler = (): void => {
        clearTimeout(id);
        this.logger.debug(`Aborting current operation ${combKey}`);
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
        reject(Error(controller.signal.reason as string));
      };

      controller.signal.addEventListener('abort', abortHandler, {once: true});
    });
  }
}
