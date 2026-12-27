import {ConfigService} from '@/config/config-service';
import {Injectable, Logger} from '@nestjs/common';
import {BaseLocalHandler} from '@/local/base-local-handler';
import {ExpressionLocalCommand} from '@/config/types/local/local-commands';
import {UnknownCommand} from '@/config/types/commands';
import {EvaluateService} from '@/local/evaluate-serivce';
import {VariableResolutionService} from '@/local/variable-resolution.service';

@Injectable()
export class ExpressionLocalHandler extends BaseLocalHandler {
  constructor(
    protected readonly logger: Logger,
    private readonly configService: ConfigService,
    private readonly evaluateService: EvaluateService,
    private readonly variableService: VariableResolutionService,
  ) {
    super();
  }

  canHandle(command: UnknownCommand): command is ExpressionLocalCommand {
    return 'expression' in command;
  }

  /* eslint-disable */
  async execute(
    command: ExpressionLocalCommand
  ): Promise<void> {
    const result = await this.evaluateService.evaluateExpression(command.expression);
    const isLocal = 'assignLocalVariable' in command;
    const varToAssign = this.variableService.getValue(isLocal ? command.assignLocalVariable : command.assignVariable);
    this.logger.debug(`Assigning ${result} to ${isLocal ? 'local ' : ''}${varToAssign} from evaluating ${command.expression}`);
    let name = varToAssign;
    let value = result;
    if (varToAssign.includes('.')) {
      const varPath = varToAssign.split('.')
      name = varPath[0];
      value = this.configService.getVariables()[varPath[0]];
      let nextVal = value;
      for (let i = 1; i < varPath.length - 1; i++) {
        nextVal = nextVal[varPath[i]]
      }
      nextVal[varPath[varPath.length - 1]] = result;
    }
    if (isLocal) {
      this.configService.setVaribleToContext(name, value);
    } else {
      this.configService.setVariable(name, value, true);
    }
  }

  /* eslint-enable */
}
