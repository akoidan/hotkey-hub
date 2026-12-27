import {z} from 'zod';
import {variableValueSchema} from '@/config/types/variables';

const reloadVariablesLocalCommandSchema = z.object({
  reloadVariables: z.union([variableValueSchema, z.string()])
    .describe('Path to a variables file. Leave it empty to reload the current one'),
}).strict().describe('Reloads current variables file or loads variables from a new place');

type ReloadVariablesLocalCommand = z.infer<typeof reloadVariablesLocalCommandSchema>;

export {reloadVariablesLocalCommandSchema};

export type {ReloadVariablesLocalCommand};
