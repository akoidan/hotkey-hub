import {Inject, Injectable} from '@nestjs/common';
import {ConfigService} from '@/config/config-service';

import {variableRegex, VariableValue} from '@/config/types/variables';
import {EvaluateService} from '@/local/evaluate-serivce';
import {SemaphorService} from '@/semaphor/semaphor-service';
import {AsyncLocalStorage} from 'async_hooks';
import {ASYNC_PROVIDER} from '@/asyncstore/async-storage-const';


@Injectable()
export class VariableResolutionService {
  public static readonly VARIABLES = 'variables';

  constructor(
    private readonly configService: ConfigService,
    private readonly evaluateService: EvaluateService,
    @Inject(ASYNC_PROVIDER)
    private readonly asyncLocalStorage: AsyncLocalStorage<Map<string, any>>
  ) {
  }

  public replaceVariables<T extends object>(obj: T): T {
    const result: Partial<T> = {};
    for (const [key, value] of Object.entries(obj) as [keyof T, T[keyof T]][]) {
      if (key === 'variables') {
        result[key] = this.replaceVarsReqursively(value);
      } else {
        result[key] = this.getValue(value);
      }
    }
    return result as T;
  }

  private replaceVarsReqursively<T>(objVars: T): T {
    if (Array.isArray(objVars)) {
      // thread each array element as the whole object
      // eslint-disable-next-line @typescript-eslint/no-unsafe-return
      return objVars.map((item: T) => this.replaceVarsReqursively<T>(item)) as unknown as T;
    }
    if (objVars && typeof objVars === 'object' && !(objVars as unknown as VariableValue).$ref) {
      const result = {} as Record<string, unknown>;
      for (const [key, value] of Object.entries(objVars)) {
        result[key] = this.replaceVarsReqursively(value);
      }
      return result as T;
    }
    return this.getValue<T>(objVars);
  }

  public getValue<T>(value: T): Exclude<T, {'$ref': any}> {
    const {varName, varExpress} = this.extractVariableName(value);
    if (!varName) {
      return value as Exclude<T, {'$ref': any}>;
    }
    const globalVars = this.configService.getGlobalVars();
    const scriptVars = this.configService.getVariables();
    const ctxVars = this.asyncLocalStorage.getStore()?.get(VariableResolutionService.VARIABLES) as Record<string, unknown> ?? {};
    if (ctxVars && varName in ctxVars) { // if object has the key, even if it's null or undefined
      return this.evaluateService.evaluateVariable<T>(varName, varExpress!, ctxVars[varName]) as unknown as Exclude<T, {'$ref': any}>;
    }
    if (varName in scriptVars) { // if object has the key, even if it's null or undefined
      return this.evaluateService.evaluateVariable<T>(varName, varExpress!, scriptVars[varName]) as unknown as Exclude<T, {'$ref': any}>;
    }
    if (varName in globalVars) { // if object has the key, even if it's null or undefined
      return this.evaluateService.evaluateVariable<T>(varName, varExpress!, globalVars[varName]) as unknown as Exclude<T, {'$ref': any}>;
    }
    const id = this.asyncLocalStorage.getStore()!.get(SemaphorService.COMB_KEY) as string;
    throw Error(`Unable to replace env variable ${(value as VariableValue)?.$ref ?? JSON.stringify(value)} for ${id}`);
  }


  private extractVariableName(variable: unknown): { varName: string | undefined, varExpress: string | undefined } {
    if (variable && (variable as VariableValue).$ref) {
      return this.extratVarNameInner((variable as VariableValue).$ref);
    }
    return {varName: undefined, varExpress: undefined};
  }

  private extratVarNameInner(expression: string): { varName: string | undefined, varExpress: string | undefined } {
    const name = variableRegex.exec(expression);
    if (!name) {
      throw Error(`Illegal varname ${expression}`);
    }
    return {varName: name.groups!.variable, varExpress: expression};
  }
}
