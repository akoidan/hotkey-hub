import {Inject, Injectable, Logger} from '@nestjs/common';
import {ABORT_CONTROLLER, ASYNC_PROVIDER, COMB_KEY, COMB_KEYSTROKE, COMB_SHORTCUT, VARIABLES} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';
import {NonResolveTG, ResolveTG, TransactionGroups} from '@/semaphor/semaphor-model';
import clc from 'cli-color';
import {ConfigCombination} from '@/config/config-model';

@Injectable()
export class SemaphorService {
  /**
   * Per-destination mutex queue. Head runs; all others block in startTransaction.
   * Each entry stores the resolve of the next waiter. FinishTransaction on the head unblocks the next one in line.
   */
  private readonly transactionGroupsQueue: TransactionGroups = {};

  /**
   * Priority of every queue entry, lower runs sooner. Kept aside, so queue entries stay as they are.
   */
  private readonly priorities = new WeakMap<ResolveTG | NonResolveTG, number>();


  constructor(
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
    private readonly logger: Logger,
  ) {
  }

  public async runOperation(shortCut: ConfigCombination, cb: (controller: AbortController) => Promise<void>): Promise<void> {
    const parts = shortCut.shortCut.split('+');
    const randomValue = `${parts[parts.length - 1]}=${this.getNewTransactionId()}`;
    this.transactionGroupsQueue[randomValue] = [];
    await this.asyncLocalStorage.run(new Map(), async() => {
      const controller =  new AbortController();
      const store = this.asyncLocalStorage.getStore()!;
      store.set(COMB_KEY, randomValue);
      store.set(COMB_KEYSTROKE, shortCut.shortCut);
      store.set(COMB_SHORTCUT, shortCut);
      store.set(ABORT_CONTROLLER, controller);
      store.set(VARIABLES, {});
      await cb(controller);
    });
  }


  public getCurrentOperationId(): string {
    return this.asyncLocalStorage.getStore()!.get(COMB_KEY) as string;
  }

  public getAbortController(): AbortController {
    return this.asyncLocalStorage.getStore()!.get(ABORT_CONTROLLER) as AbortController;
  }

  public async spawnPromiseChild(i: string, cb: () => Promise<void>, separator: string = '-'): Promise<void> {
    const controller = this.getAbortController();
    const parentId = this.getCurrentOperationId();
    const newId = `${parentId}${separator}${i}`;
    const newStorageMap: Map<string, any> = new Map<string, any>()
      .set(COMB_KEY, newId)
      .set(COMB_KEYSTROKE, parentId)
      .set(ABORT_CONTROLLER, controller)
      .set(VARIABLES, this.asyncLocalStorage.getStore()!.get(VARIABLES) ?? {});
    await this.asyncLocalStorage.run(newStorageMap, cb);
    this.logger.verbose(`All actions for ${parentId} are completed`);
  }

  // public async* spawnGeneratorChild(
  //   i: string,
  //   cb: () => Promise<void>, separator: string = '-'
  // ): Promise<void> {
  //   this.logger.debug('Spawning new req-id');
  //   const parentId = this.getCurrentOperationId();
  //   const newId = `${parentId}${separator}${i}`;
  //   const newStorageMap = new Map<string, any>(this.asyncLocalStorage.getStore());
  //   newStorageMap.set(SemaphorService.COMB_KEY, newId);
  //
  //   const gen = cb();
  //   let result: IteratorResult<QueueItem, void>;
  //   do {
  //     // awaiting run here, so we would have asynlocalstorage context
  //     // otherwise e.g. with this yield *this.asyncLocalStorage.run(newStorageMap, cb)
  //     // we will lose context
  //     result = await this.asyncLocalStorage.run(newStorageMap, async() => {
  //       this.logger.debug('Pushing item into execution queue');
  //       return gen.next();
  //     });
  //     this.logger.debug(`Notifying executor to process next queue item ${i}`);
  //     yield result.value || 0;
  //   } while (!result.done);
  //
  //   this.logger.debug('Current Queue is complete');
  //   return result.value;
  // }

  public finishTransaction(transactionGroup: string, transactionId: string): void {
    this.logger.verbose(`Finishing transactions on ${transactionGroup}: ${transactionId}`);
    const currentState = this.transactionGroupsQueue[transactionGroup];
    const i = currentState.findIndex(a => a.transactionId === transactionId);
    if (i < 0) {
      throw Error(`Can't find info about Tx=${transactionId} in the transactionGroups`);
    }
    if (i === 0) {
      // Probably this transaction is finished, abort cannot be fired from startTransaction
      // Since first transaction doesnt wait for other transaction
      // Before: T1 -> T2 -> T3 -> T4
      // After: T2 -> T3 -> T4 (t2 is resolved from T1)
      const elements = currentState.shift();
      if (elements!.resolve) {
        this.logger.verbose(`Releaseing ${elements!.resolveFrom}`);
        elements!.resolve();
      }
    } else {
      // probably abort fired from T2, I dont think other cases possible
      // Since 2nd transaction cannot be finished (since it has to wait until 1st finishes in order to run)
      // Before: T1 -> T2 -> T3 -> T4, drop T3
      // After: T1 -> T2 -> T4
      currentState[i - 1].resolve = currentState[i].resolve;
      currentState[i - 1].resolveFrom = currentState[i].resolveFrom;
      currentState.splice(i, 1);
    }
  }

  public getNewTransactionId(): string {
    return Math.random().toString(36).substring(2, 5);
  }

  /**
   * The head (index 0) is running and can't be overtaken. Among the waiters, go before the first one
   * with a bigger priority number: lower number runs sooner, the same number keeps FIFO order.
   */
  private getQueuePosition(queue: (ResolveTG | NonResolveTG)[], priority: number): number {
    for (let i = 1; i < queue.length; i++) {
      if ((this.priorities.get(queue[i]) ?? 0) > priority) {
        return i;
      }
    }
    return queue.length;
  }

  public async startTransaction(trasactionGroup: string, transactionId: string, priority: number = 0): Promise<void> {
    let currentState = this.transactionGroupsQueue[trasactionGroup];
    if (!currentState) {
      // eslint-disable-next-line no-multi-assign
      currentState = this.transactionGroupsQueue[trasactionGroup] = [];
    }
    const controller: AbortController = this.asyncLocalStorage.getStore()!.get(ABORT_CONTROLLER) as AbortController;
    const combKey  = this.asyncLocalStorage.getStore()!.get(COMB_KEY) as string;
    if (currentState.length > 0) {
      if (currentState[0].transactionId === transactionId) {
        this.logger.verbose(`Continuing inside transaction ${transactionId}`);
        return;
      }

      const position = this.getQueuePosition(currentState, priority);
      const predecessor = currentState[position - 1];
      this.logger.log(`Created a new transaction ${clc.yellow(transactionId)} ` +
        `but waiting ${clc.yellow(predecessor.transactionId)} to finish`);

      let abortHandler :(() => void)|null = null;

      await new Promise<void>((resolve, reject) => {
        // Every entry wakes the next one. Insert this one between predecessor and its successor:
        // predecessor now wakes this one, and this one takes over waking the successor (null if it's the last).
        const entry = {
          transactionId,
          resolve: predecessor.resolve,
          resolveFrom: predecessor.resolveFrom,
        } as ResolveTG | NonResolveTG;
        predecessor.resolve = resolve;
        predecessor.resolveFrom = transactionId;
        this.priorities.set(entry, priority);
        abortHandler = (): void => {
          this.logger.debug(`Aborting current operation ${combKey}`);
          reject(Error(controller.signal.reason as string));
        };
        controller.signal.addEventListener('abort', abortHandler, {once: true});
        currentState.splice(position, 0, entry); // queue this new transaction, so later ones with the same priority won't come before it
      });
      controller.signal.removeEventListener('abort', abortHandler!);

      this.logger.verbose(`Lock released. Starting new transaction ${transactionId}`);
    } else {
      this.logger.verbose(`Starting new transaction ${transactionId} in ${trasactionGroup}`);
      currentState.push({transactionId, resolve: null, resolveFrom: null});
    }
  }
}
