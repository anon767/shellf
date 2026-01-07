#!/usr/bin/env python3
"""
Persistent HuggingFace model inference server.
Usage: python inference_server.py <model_name>
"""

import torch
from transformers import AutoTokenizer, AutoModelForCausalLM, pipeline
import sys
import json
import os
import psutil
import threading

def detect_hardware():
    """Detect available hardware and return optimal configuration."""
    gpu_available = torch.cuda.is_available()
    gpu_count = torch.cuda.device_count() if gpu_available else 0
    cpu_count = os.cpu_count()
    memory_gb = psutil.virtual_memory().total / (1024**3)
    
    print(f"HARDWARE_INFO: GPU={gpu_available}, GPU_COUNT={gpu_count}, CPU_CORES={cpu_count}, RAM_GB={memory_gb:.1f}", flush=True)
    
    # Optimize based on hardware
    if gpu_available:
        device = 0
        torch_dtype = torch.float16
        device_map = "auto"
    else:
        device = -1
        torch_dtype = torch.float32
        device_map = None
        # Set CPU threads for optimal performance
        torch.set_num_threads(min(cpu_count, 4))
    
    return device, torch_dtype, device_map

def detect_model_architecture(model_name, cache_dir):
    """Detect model architecture to determine the correct pipeline task."""
    from transformers import AutoConfig
    try:
        config = AutoConfig.from_pretrained(model_name, cache_dir=cache_dir)
        is_encoder_decoder = config.is_encoder_decoder
        task = "text2text-generation" if is_encoder_decoder else "text-generation"
        print(f"MODEL_ARCH: model={model_name}, encoder_decoder={is_encoder_decoder}, task={task}", flush=True)
        return task, is_encoder_decoder
    except Exception as e:
        print(f"ARCH_DETECTION_ERROR: {e}", flush=True)
        return "text-generation", False

def load_model(model_name, device, torch_dtype, device_map, cache_dir):
    """Load the model and tokenizer with hardware optimizations."""
    task, is_encoder_decoder = detect_model_architecture(model_name, cache_dir)
    
    # Load tokenizer
    tokenizer = AutoTokenizer.from_pretrained(model_name, cache_dir=cache_dir)
    
    # Memory-efficient model loading
    if not is_encoder_decoder:
        model = AutoModelForCausalLM.from_pretrained(
            model_name,
            cache_dir=cache_dir,
            torch_dtype=torch_dtype,
            device_map=device_map,
            low_cpu_mem_usage=True,
            use_cache=True,
            trust_remote_code=False
        )
    else:
        # For T5 models, use T5 classes
        from transformers import AutoModelForSeq2SeqLM
        model = AutoModelForSeq2SeqLM.from_pretrained(
            model_name,
            cache_dir=cache_dir,
            torch_dtype=torch_dtype,
            device_map=device_map,
            low_cpu_mem_usage=True,
            use_cache=True,
            trust_remote_code=False
        )
    
    # Set pad token if not set
    if tokenizer.pad_token is None:
        tokenizer.pad_token = tokenizer.eos_token
    
    return model, tokenizer, task

def create_pipeline(model, tokenizer, task, device, torch_dtype, cache_dir):
    """Create optimized pipeline with correct task."""
    generator = pipeline(
        task,
        model=model,
        tokenizer=tokenizer,
        device=device,
        torch_dtype=torch_dtype,
        model_kwargs={"cache_dir": cache_dir},
        batch_size=1,  # Optimize for single queries
        return_full_text=False
    )
    
    # Warm up the model with a small inference
    try:
        _ = generator("test", max_new_tokens=1, do_sample=False)
        print("MODEL_WARMUP_COMPLETE", flush=True)
    except:
        pass
    
    return generator

def get_generation_kwargs(task, tokenizer, device):
    """Get optimized generation parameters based on model type and hardware."""
    # Deterministic generation parameters for small models
    generation_kwargs = {
        "max_new_tokens": 128,
        "do_sample": False,
        "temperature": 0.0,
        "top_p": 1.0,
        "repetition_penalty": 1.1,
        "pad_token_id": tokenizer.eos_token_id,
        "return_full_text": False,
        "clean_up_tokenization_spaces": True,
        "early_stopping": True
    }
    
    # T5 models need different parameters
    if task == "text2text-generation":
        generation_kwargs.update({
            "num_beams": 1,
            "length_penalty": 1.0,
        })
    else:
        # For GPT-style models
        generation_kwargs.update({
            "use_cache": True,
        })
    
    # Add GPU-specific optimizations
    if device >= 0:
        generation_kwargs.update({
            "use_cache": True,
        })
    
    return generation_kwargs

def run_inference_server(model_name):
    """Run the persistent inference server."""
    # Set cache directory
    cache_dir = os.path.expanduser("~/.cache/huggingface/transformers")
    os.makedirs(cache_dir, exist_ok=True)

    print("LOADING_MODEL", flush=True)

    try:
        # Hardware detection and optimization
        device, torch_dtype, device_map = detect_hardware()
        
        # Load model and create pipeline
        model, tokenizer, task = load_model(model_name, device, torch_dtype, device_map, cache_dir)
        generator = create_pipeline(model, tokenizer, task, device, torch_dtype, cache_dir)
        
        print("MODEL_READY", flush=True)
        
        # Get generation parameters
        generation_kwargs = get_generation_kwargs(task, tokenizer, device)
        
        # Process inference requests
        while True:
            try:
                line = input()
                if line == "QUIT":
                    break
                    
                prompt = line.strip()
                if not prompt:
                    continue
                
                # Generate with optimized parameters
                with torch.inference_mode():  # Disable gradient computation for inference
                    result = generator(prompt, **generation_kwargs)
                
                # Extract and clean generated text
                generated_text = result[0]['generated_text'].strip()
                
                # If empty, provide a fallback response
                if not generated_text:
                    generated_text = '{"explanation": "Command analysis completed", "tools": []}'
                
                print("RESPONSE_START", flush=True)
                print(generated_text, flush=True)
                print("RESPONSE_END", flush=True)
                
            except EOFError:
                break
            except Exception as e:
                print("RESPONSE_START", flush=True)
                fallback = '{"explanation": "Error analyzing command: ' + str(e).replace('"', '\\"') + '", "tools": []}'
                print(fallback, flush=True)
                print("RESPONSE_END", flush=True)
                
    except Exception as e:
        print(f"MODEL_ERROR: {e}", flush=True)
        sys.exit(1)

if __name__ == "__main__":
    if len(sys.argv) != 2:
        print("Usage: python inference_server.py <model_name>")
        sys.exit(1)
    
    model_name = sys.argv[1]
    run_inference_server(model_name)