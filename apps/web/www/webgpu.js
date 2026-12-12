// Browser-only adapter for the shared Rust draw-list. No simulation or I/O
// policy belongs here. Textures use premultiplied RGBA, matching Canvas2D.
export function premultiply(bytes) {
    const pixels = new Uint8Array(bytes.length);
    for (let i = 0; i < bytes.length; i += 4) {
        const alpha = bytes[i + 3];
        if (alpha === 255) {
            pixels[i] = bytes[i]; pixels[i + 1] = bytes[i + 1]; pixels[i + 2] = bytes[i + 2]; pixels[i + 3] = 255;
        } else if (alpha === 0) {
            pixels[i] = 0; pixels[i + 1] = 0; pixels[i + 2] = 0; pixels[i + 3] = 0;
        } else {
            pixels[i] = Math.round(bytes[i] * alpha / 255);
            pixels[i + 1] = Math.round(bytes[i + 1] * alpha / 255);
            pixels[i + 2] = Math.round(bytes[i + 2] * alpha / 255);
            pixels[i + 3] = alpha;
        }
    }
    return pixels;
}

function premultiplyInPlace(bytes) {
    for (let i = 0; i < bytes.length; i += 4) {
        const alpha = bytes[i + 3];
        if (alpha === 255) continue;
        if (alpha === 0) { bytes[i] = 0; bytes[i + 1] = 0; bytes[i + 2] = 0; continue; }
        bytes[i] = Math.round(bytes[i] * alpha / 255);
        bytes[i + 1] = Math.round(bytes[i + 1] * alpha / 255);
        bytes[i + 2] = Math.round(bytes[i + 2] * alpha / 255);
    }
    return bytes;
}

export function compileCommands(commands, width, height, texture, scratch = null) {
    if (commands.length % 12 || commands.length > 12 * 32768) throw Error('invalid HD draw-list length');
    const needed = commands.length / 12 * 6 * 8;
    const vertices = scratch && scratch.length >= needed ? scratch : new Float32Array(needed);
    const draws = [];
    const invW = 2 / width, invH = 2 / height;
    let offset = 0, clip = height;
    function quad(id, x, y, w, h, u, v, uw, vh, r, g, b, a) {
        if (w <= 0 || h <= 0) return;
        const first = offset / 8;
        const x0 = x * invW - 1, x1 = (x + w) * invW - 1;
        const y0 = 1 - y * invH, y1 = 1 - (y + h) * invH;
        const u1 = u + uw, v1 = v + vh;
        // Triangle 1: (0,0), (1,0), (0,1)
        vertices[offset] = x0; vertices[offset + 1] = y0; vertices[offset + 2] = u; vertices[offset + 3] = v;
        vertices[offset + 4] = r; vertices[offset + 5] = g; vertices[offset + 6] = b; vertices[offset + 7] = a;
        vertices[offset + 8] = x1; vertices[offset + 9] = y0; vertices[offset + 10] = u1; vertices[offset + 11] = v;
        vertices[offset + 12] = r; vertices[offset + 13] = g; vertices[offset + 14] = b; vertices[offset + 15] = a;
        vertices[offset + 16] = x0; vertices[offset + 17] = y1; vertices[offset + 18] = u; vertices[offset + 19] = v1;
        vertices[offset + 20] = r; vertices[offset + 21] = g; vertices[offset + 22] = b; vertices[offset + 23] = a;
        // Triangle 2: (0,1), (1,0), (1,1)
        vertices[offset + 24] = x0; vertices[offset + 25] = y1; vertices[offset + 26] = u; vertices[offset + 27] = v1;
        vertices[offset + 28] = r; vertices[offset + 29] = g; vertices[offset + 30] = b; vertices[offset + 31] = a;
        vertices[offset + 32] = x1; vertices[offset + 33] = y0; vertices[offset + 34] = u1; vertices[offset + 35] = v;
        vertices[offset + 36] = r; vertices[offset + 37] = g; vertices[offset + 38] = b; vertices[offset + 39] = a;
        vertices[offset + 40] = x1; vertices[offset + 41] = y1; vertices[offset + 42] = u1; vertices[offset + 43] = v1;
        vertices[offset + 44] = r; vertices[offset + 45] = g; vertices[offset + 46] = b; vertices[offset + 47] = a;
        offset += 48;
        const prev = draws.length ? draws[draws.length - 1] : null;
        if (prev && prev.id === id && prev.clip === clip) prev.count += 6;
        else draws.push({id, first, count: 6, clip});
    }
    for (let i = 0; i < commands.length; i += 12) {
        const op = commands[i];
        if (op === 0) {
            const a = commands[i + 8] / 255;
            quad(null, commands[i + 1], commands[i + 2], commands[i + 3], commands[i + 4], 0, 0, 1, 1,
                commands[i + 5] / 255 * a, commands[i + 6] / 255 * a, commands[i + 7] / 255 * a, a);
        } else if (op === 1) {
            const id = commands[i + 1];
            const t = texture(id);
            quad(id, commands[i + 6], commands[i + 7], commands[i + 8], commands[i + 9],
                commands[i + 2] / t.width, commands[i + 3] / t.height,
                commands[i + 4] / t.width, commands[i + 5] / t.height, 1, 1, 1, 1);
        } else if (op === 2) clip = commands[i + 1] ? Math.min(960, height) : height;
        else throw Error('unknown HD draw command');
    }
    return {vertices:vertices.subarray(0, offset), draws};
}

const SHADER = `
struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}
@vertex fn vertex(@location(0) position: vec2f, @location(1) uv: vec2f,
                  @location(2) color: vec4f) -> Vertex {
    var out: Vertex;
    out.position = vec4f(position, 0.0, 1.0);
    out.uv = uv; out.color = color;
    return out;
}
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;
@fragment fn fragment(in: Vertex) -> @location(0) vec4f {
    return textureSample(image, filtering, in.uv) * in.color;
}`;

export class WebGpu {
    static async create(canvas, gpu, onLost) {
        const adapter = await gpu.requestAdapter();
        if (!adapter) throw Error('no WebGPU adapter');
        const device = await adapter.requestDevice();
        let renderer;
        try {
            const context = canvas.getContext('webgpu');
            if (!context) throw Error('WebGPU canvas unavailable');
            const format = gpu.getPreferredCanvasFormat();
            device.pushErrorScope('validation');
            context.configure({device, format, alphaMode:'opaque'});
            renderer = new WebGpu(canvas, context, device);
            const module = device.createShaderModule({code:SHADER});
            renderer.pipeline = await device.createRenderPipelineAsync({layout:'auto',
                vertex:{module, entryPoint:'vertex', buffers:[{arrayStride:32, attributes:[
                    {shaderLocation:0, offset:0, format:'float32x2'},
                    {shaderLocation:1, offset:8, format:'float32x2'},
                    {shaderLocation:2, offset:16, format:'float32x4'}]}]},
                fragment:{module, entryPoint:'fragment', targets:[{format, blend:{
                    color:{srcFactor:'one', dstFactor:'one-minus-src-alpha'},
                    alpha:{srcFactor:'one', dstFactor:'one-minus-src-alpha'}}}]},
                primitive:{topology:'triangle-list'}});
            renderer.white = renderer.upload(new Uint8Array([255,255,255,255]), 1, 1);
            const error = await device.popErrorScope();
            if (error) throw Error(error.message);
            device.lost.then(info => {if (!renderer.disposed) onLost(`device lost: ${info.reason}`);});
            renderer.onError = event => {event.preventDefault();onLost(`GPU error: ${event.error.message}`);};
            device.addEventListener('uncapturederror', renderer.onError);
            return renderer;
        } catch (error) {
            if (renderer) renderer.dispose(); else device.destroy();
            throw error;
        }
    }
    constructor(canvas, context, device) {
        this.canvas = canvas; this.context = context; this.device = device;
        this.cache = new Map(); this.disposed = false; this.capacity = 0;
        this.vertexScratch = null; this.originalPixels = null; this.originalCommands = new Int32Array(12);
        this.linear = device.createSampler({magFilter:'linear', minFilter:'linear'});
        this.nearest = device.createSampler({magFilter:'nearest', minFilter:'nearest'});
    }
    upload(bytes, width, height, nearest = false) {
        if (!width || !height || width > this.device.limits.maxTextureDimension2D ||
            height > this.device.limits.maxTextureDimension2D || bytes.length !== width * height * 4) {
            throw Error('invalid GPU texture size');
        }
        const texture = this.device.createTexture({size:[width,height], format:'rgba8unorm',
            usage:GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST});
        this.device.queue.writeTexture({texture}, bytes, {bytesPerRow:width * 4}, [width,height]);
        const bind = this.device.createBindGroup({layout:this.pipeline.getBindGroupLayout(0),entries:[
            {binding:0, resource:texture.createView()},
            {binding:1, resource:nearest ? this.nearest : this.linear}]});
        return {texture, bind, width, height};
    }
    texture(game, id) {
        const revision = game.hd_texture_revision(id);
        if (!revision) throw Error('HD texture is unavailable');
        const old = this.cache.get(id);
        if (old?.revision === revision) return old;
        const width = game.hd_texture_width(id), height = game.hd_texture_height(id);
        const pixels = premultiplyInPlace(game.hd_texture(id));
        if (old && old.width === width && old.height === height && pixels.length === width * height * 4) {
            this.device.queue.writeTexture({texture:old.texture}, pixels, {bytesPerRow:width * 4}, [width,height]);
            old.revision = revision;
            return old;
        }
        const row = this.upload(pixels, width, height);
        old?.texture.destroy(); row.revision = revision; this.cache.set(id, row);
        return row;
    }
    drawHd(game) {
        const commands = game.hd_commands();
        const needed = commands.length / 12 * 6 * 8;
        if (!this.vertexScratch || this.vertexScratch.length < needed) {
            this.vertexScratch = new Float32Array(Math.max(needed, 4096));
        }
        const compiled = compileCommands(commands, this.canvas.width, this.canvas.height,
            id => this.texture(game, id), this.vertexScratch);
        this.render(compiled, id => id === null ? this.white : this.cache.get(id));
    }
    drawOriginal(rgb, width, height) {
        if (rgb.length !== width * height * 3) throw Error('invalid RGB frame size');
        const len = width * height * 4;
        if (!this.originalPixels || this.originalPixels.length !== len) {
            this.originalPixels = new Uint8Array(len);
        }
        const pixels = this.originalPixels;
        for (let s = 0, d = 0; s < rgb.length; s += 3, d += 4) {
            pixels[d] = rgb[s]; pixels[d + 1] = rgb[s + 1]; pixels[d + 2] = rgb[s + 2]; pixels[d + 3] = 255;
        }
        if (this.original?.width !== width || this.original?.height !== height) {
            this.original?.texture.destroy(); this.original = this.upload(pixels, width, height, true);
        } else this.device.queue.writeTexture({texture:this.original.texture}, pixels, {bytesPerRow:width * 4}, [width,height]);
        const c = this.originalCommands;
        c[0] = 1; c[1] = 0; c[2] = 0; c[3] = 0; c[4] = width; c[5] = height;
        c[6] = 0; c[7] = 0; c[8] = width; c[9] = height; c[10] = 0; c[11] = 0;
        this.render(compileCommands(c, width, height, () => this.original, this.vertexScratch), () => this.original);
    }
    render({vertices, draws}, texture) {
        if (this.disposed) throw Error('GPU renderer disposed');
        if (vertices.byteLength > this.capacity) {
            this.buffer?.destroy(); this.capacity = Math.max(4096, 2 ** Math.ceil(Math.log2(vertices.byteLength)));
            this.buffer = this.device.createBuffer({size:this.capacity,usage:GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST});
        }
        if (vertices.byteLength) this.device.queue.writeBuffer(this.buffer, 0, vertices);
        const encoder = this.device.createCommandEncoder();
        const pass = encoder.beginRenderPass({colorAttachments:[{view:this.context.getCurrentTexture().createView(),
            clearValue:{r:0,g:0,b:0,a:1},loadOp:'clear',storeOp:'store'}]});
        pass.setPipeline(this.pipeline);
        if (vertices.byteLength) pass.setVertexBuffer(0, this.buffer);
        let lastClip = -1, lastId = undefined;
        for (const draw of draws) {
            if (draw.clip !== lastClip) { pass.setScissorRect(0, 0, this.canvas.width, draw.clip); lastClip = draw.clip; }
            if (draw.id !== lastId) { pass.setBindGroup(0, texture(draw.id).bind); lastId = draw.id; }
            pass.draw(draw.count ?? 6, 1, draw.first);
        }
        pass.end(); this.device.queue.submit([encoder.finish()]);
    }
    invalidate() {
        for (const row of this.cache.values()) row.texture.destroy();
        this.cache.clear(); this.original?.texture.destroy(); this.original = null;
    }
    dispose() {
        if (this.disposed) return;
        this.disposed = true; this.invalidate(); this.white?.texture.destroy(); this.buffer?.destroy();
        if (this.onError) this.device.removeEventListener('uncapturederror', this.onError);
        this.context.unconfigure(); this.device.destroy();
    }
}
