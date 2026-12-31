import {z} from 'zod';
import {variableValueSchema} from '@/config/types/variables';

const msOrRef = z.union([variableValueSchema, z.number().nonnegative()]);
const fractionOrRef = z.union([variableValueSchema, z.number().min(0).max(1)]);

const delayLocalCommandSchema = z.object({
  delay: msOrRef.describe('Time to wait in milliseconds. A $ref can also point to a variable with a whole delay object ' +
    '({delay, deviation, hugeDelay, ...}), e.g. a config wide delay that a shortcut changes at run time. Fields set here override it.'),
  deviation: fractionOrRef.optional()
    .describe('Randomness of the delay. Final delay = delay ± (delay * deviation). ' +
      'E.g. 0.2 with 1000ms gives a random delay between 800ms and 1200ms.'),
  hugeDelay: msOrRef.optional()
    .describe('Extra time in milliseconds added on top of the delay when hugeDelayChance hits.'),
  hugeDelayChance: fractionOrRef.optional()
    .describe('Probability (0 to 1) of adding hugeDelay.'),
  hugeDelayDeviation: fractionOrRef.optional()
    .describe('Randomness of hugeDelay. Final huge delay = hugeDelay ± (hugeDelay * hugeDelayDeviation).'),
})
  .strict()
  .describe('Waits before running the next command. It doesn\'t lock any PC: ' +
    'to keep other commands off a PC while waiting, put it in a transaction named after that PC together with the commands before it.');

type DelayLocalCommand = z.infer<typeof delayLocalCommandSchema>;

export {
  delayLocalCommandSchema,
};

export type {
  DelayLocalCommand,
};
