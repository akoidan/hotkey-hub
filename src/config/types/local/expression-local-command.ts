import {z} from 'zod';
import {variableValueSchema} from '@/config/types/variables';

const expressionSchema = z.string().superRefine((expr, ctx) => {
  try {
    // eslint-disable-next-line
    new Function(`return (${expr});`);
  } catch (e: any) {
    ctx.addIssue({
      code: 'custom',
      path: [],
      message: `"${expr}" is not a valid expression, because of ${e?.message ?? e}`,
    });
  }
}).describe('JS like expression that evaluates to some values. E.g. x*2.');

// Exactly one of assignVariable / assignLocalVariable is allowed.
// Each branch is strict, so an object with both keys fails both branches (unrecognized key),
// and an object with neither fails both (missing required key).
// A union (instead of a refine) is used so the constraint also shows up in the generated JSON schema.
const expressionLocalCommandSchema = z.union([
  z.object({
    assignVariable: z.union([variableValueSchema, z.string()]).describe('Name of the variable to store the expression result. ' +
      'This variable can be referenced in subsequent commands using {{variableName}} syntax. ' +
      'It will be saved forever globally and also to variables.json file'),
    expression: expressionSchema,
  }).strict(),
  z.object({
    assignLocalVariable: z.union([variableValueSchema, z.string()]).describe('Name of the variable to store the expression result. ' +
      'This variable can be referenced in subsequent commands using {{variableName}} syntax. ' +
      'It will be only accessible withing this scope and inner scope'),
    expression: expressionSchema,
  }).strict(),
]).describe('Allows to create/assign a variable by expression.');

type ExpressionLocalCommand = z.infer<typeof expressionLocalCommandSchema>;
type Expression = z.infer<typeof expressionSchema>;

export {
  expressionSchema,
  expressionLocalCommandSchema,
};

export type {
  Expression,
  ExpressionLocalCommand,
};
