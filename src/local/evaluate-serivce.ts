import {ConfigService} from '@/config/config-service';
import {Inject, Injectable, Logger} from '@nestjs/common';
import {Expression} from '@/config/types/local/expression-local-command';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {ASYNC_PROVIDER} from '@/asyncstore/async-storage-const';
import {AsyncLocalStorage} from 'async_hooks';
import {VariableResolutionService} from '@/local/variable-resolution.service';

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

  public evaluateExpression(expr: Expression) {
    if (expr === undefined) {
      return undefined
    }
    if (expr.trim() === "") {
      return "";
    }
    if (typeof expr !== 'string') {
      throw Error(`Cannot evaluate ${JSON.stringify(expr)}, it must be a string`);
    }
    const variables = {...this.configService.getVariables(), ...this.asyncLocalStorage.getStore()?.get(VariableResolutionService.VARIABLES)};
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
