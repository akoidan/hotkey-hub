import {z} from 'zod';
import {makeVariableUnion} from '@/config/types/variables';
import {baseRemoteCommandSchema} from '@/config/types/remote/base-remote-command';

// matches MousePositionRRDto (POST /mouse/move-left-click)
const mouseMoveClickRemoteVariableSchema = z.object({
  x: z.number()
    .describe('X coordinate for mouse cursor.'),
  y: z.number()
    .describe('Y coordinate for mouse cursor.'),
}).strict();

// matches MouseMoveHumanRequestDto (POST /mouse/move-human)
const mouseMoveRemoteVariableSchema = z.object({
  x: z.number()
    .describe('X coordinate for mouse cursor.'),
  y: z.number()
    .describe('Y coordinate for mouse cursor.'),
  pixelsPerIteration: z.number().default(20).optional()
    .describe('Pixels to move per iteration for smooth movement.'),
  delayBetweenIterations: z.number().optional()
    .describe('Delay (ms) between movement iterations. Higher value = slower movement.'),
  destinationRandomX: z.number().optional()
    .describe('Maximum random offset in pixels from the target X coordinate. Adds natural imprecision to final position.'),
  destinationRandomY: z.number().optional()
    .describe('Maximum random offset in pixels from the target Y coordinate. Adds natural imprecision to final position.'),
  curveIntensity: z.number().optional()
    .describe('How much the path curves instead of going straight to the target.'),
  curveIntensityDeviation: z.number().optional()
    .describe('Random deviation of curveIntensity, so every movement has a different path.'),
}).strict();

const mouseButton = z.enum(['LEFT', 'RIGHT', 'MIDDLE']).describe('Identifier of a mouse button');

// matches MouseClickRequestDto (POST /mouse/click)
const mouseButtonVariableSchema = z.object({
  button: mouseButton.default('LEFT').optional(),
}).strict();


const mouseMoveClickRemoteCommandVariableSchema = makeVariableUnion(mouseMoveClickRemoteVariableSchema);
const mouseMoveRemoteCommandVariableSchema = makeVariableUnion(mouseMoveRemoteVariableSchema);
const mouseClickRemoteCommandVariablesSchema = makeVariableUnion(mouseButtonVariableSchema);

const mouseMoveClickRemoteCommandSchema = baseRemoteCommandSchema.extend({
  performOnRemote: z.literal('mouseMoveLeftClick'),
  variables: mouseMoveClickRemoteCommandVariableSchema,
}).strict().describe('Moves mouse cursor to specified screen coordinates at once (no human-like movement) and performs a left-click. ' +
  'Use mouseMove + mouseClick for a human-like movement.');

const mouseMoveRemoteCommandSchema = baseRemoteCommandSchema.extend({
  performOnRemote: z.literal('mouseMove'),
  variables: mouseMoveRemoteCommandVariableSchema,
}).strict().describe('Moves mouse cursor to specified screen coordinates like a human would: in small steps along a curve.');

const mouseClickRemoteCommandSchema = baseRemoteCommandSchema.extend({
  performOnRemote: z.literal('mouseClick'),
  variables: mouseClickRemoteCommandVariablesSchema.default({button: 'LEFT'}), // button default only applies to an existing object
}).strict()
  .describe('Clicks a mouse button at the current cursor position without moving the mouse. ' +
    'Left button if variables or button are omitted, e.g. {"performOnRemote": "mouseClick", "destination": "pc1"}.');

const mouseCommandsSchema = z.union([
  mouseMoveClickRemoteCommandSchema,
  mouseMoveRemoteCommandSchema,
  mouseClickRemoteCommandSchema,
]).describe('Mouse-related remote commands');

type MouseMoveClickRemoteVariable = z.infer<typeof mouseMoveClickRemoteVariableSchema>;
type MouseMoveRemoteVariable = z.infer<typeof mouseMoveRemoteVariableSchema>;
type MouseClickRemoteVariable = z.infer<typeof mouseButtonVariableSchema>;
type MouseMoveClickRemoteCommand = z.infer<typeof mouseMoveClickRemoteCommandSchema>;
type MouseMoveRemoteCommand = z.infer<typeof mouseMoveRemoteCommandSchema>;
type MouseClickRemoteCommand = z.infer<typeof mouseClickRemoteCommandSchema>;

export type {
  MouseMoveRemoteCommand,
  MouseMoveRemoteVariable,
  MouseMoveClickRemoteVariable,
  MouseMoveClickRemoteCommand,
  MouseClickRemoteCommand,
  MouseClickRemoteVariable,
};

export {
  mouseClickRemoteCommandSchema,
  mouseMoveRemoteCommandSchema,
  mouseButton,
  mouseClickRemoteCommandVariablesSchema,
  mouseMoveClickRemoteCommandSchema,
  mouseCommandsSchema,
  mouseMoveClickRemoteCommandVariableSchema,
  mouseMoveRemoteCommandVariableSchema,
  mouseMoveClickRemoteVariableSchema,
  mouseMoveRemoteVariableSchema,
};
