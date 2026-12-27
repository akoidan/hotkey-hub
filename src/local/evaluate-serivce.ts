import {ConfigService} from '@/config/config-service';
import {Inject, Injectable, Logger} from '@nestjs/common';
import {Expression} from '@/config/types/local/expression-local-command';
import {ABORT_CONTROLLER, ASYNC_PROVIDER, VARIABLES} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';

@Injectable()
export class EvaluateService {
  constructor(
    private readonly logger: Logger,
    private readonly configService: ConfigService,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>,
  ) {
  }

  /* eslint-disable */
  public evaluateVariable<T>(varName: string, variableExpression: string, varValue: unknown): T {
    return Function(`__${varName}`, `return __${variableExpression};`)(varValue);
  }

  public async evaluateExpression(expr: Expression): Promise<any> {
    // Expressions are the only thing local-only loops (expression/if/print) await.
    // Without giving control back, such loop never lets timers, http responses or hotkeys (incl. pause) run, and the app freezes.
    // setImmediate instead of setTimeout(0): setTimeout is clamped to >= 1ms, which would slow down every if/expression
    await new Promise<void>(resolve => setImmediate(resolve));
    const controller = this.asyncLocalStorage.getStore()?.get(ABORT_CONTROLLER) as AbortController | undefined;
    if (controller?.signal.aborted) {
      // keep the reason in the message, so pausable/restart stop is logged as stopped, not as an error
      throw Error(String(controller.signal.reason));
    }
    if (expr === undefined) {
      return undefined
    }
    if (expr.trim() === "") {
      return "";
    }
    if (typeof expr !== 'string') {
      throw Error(`Cannot evaluate ${JSON.stringify(expr)}, it must be a string`);
    }
    const variables = {...this.configService.getVariables(), ...this.asyncLocalStorage.getStore()?.get(VARIABLES)};
    const reserved = new Set(['this', 'arguments', 'eval', 'function', 'return', 'var', 'let', 'const']);

    const varMap: Record<string, any> = {};
    const argNames = [];
    const argValues = [];

    for (const [key, value] of Object.entries(variables)) {
      const safeKey = reserved.has(key) ? `__${key}` : key;
      varMap[key] = safeKey;
      argNames.push(safeKey);
      argValues.push(value);
    }

    // Replace variable names in the expression
    for (const [original, safe] of Object.entries(varMap)) {
      const regex = new RegExp(`\\b${original}\\b`, 'g');
      expr = expr.replace(regex, safe);
    }

    const f = new Function(...argNames, `return (${expr});`);
    const result = f(...argValues);
    return result;
  }

  /* eslint-enable */
}
