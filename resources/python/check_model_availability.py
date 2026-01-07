#!/usr/bin/env python3
"""
Check if a HuggingFace model is available locally.
Usage: python check_model_availability.py <model_name>
"""

import os
import sys
from transformers import AutoTokenizer, AutoModelForCausalLM
import psutil
import torch

def check_model_availability(model_name):
    try:
        # Check available memory first for large models
        memory = psutil.virtual_memory()
        available_gb = memory.available / (1024**3)
        
        # Estimate model memory requirements (rough approximation)
        model_size_estimates = {
            "mistralai/Mistral-7B": 14.0,
            "Qwen/Qwen2.5-7B": 14.0,
            "meta-llama/Llama-2-7b": 14.0,
            "meta-llama/Meta-Llama-3-8B": 16.0,
        }
        
        estimated_memory = model_size_estimates.get(model_name, 2.0)  # Default 2GB for small models
        
        if available_gb < estimated_memory:
            print(f"insufficient_memory: need {estimated_memory}GB, have {available_gb:.1f}GB")
            sys.exit(1)
        
        # Try to load tokenizer (lightweight check)
        tokenizer = AutoTokenizer.from_pretrained(model_name, local_files_only=True)
        print('available')
    except Exception as e:
        print(f'not_available: {e}')

if __name__ == "__main__":
    if len(sys.argv) != 2:
        print("Usage: python check_model_availability.py <model_name>")
        sys.exit(1)
    
    model_name = sys.argv[1]
    check_model_availability(model_name)