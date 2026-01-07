#!/usr/bin/env python3
"""
Download a HuggingFace model.
Usage: python download_model.py <model_name>
"""

import sys
from transformers import AutoTokenizer, AutoModelForCausalLM
import torch

def download_model(model_name):
    print("Downloading tokenizer...")
    tokenizer = AutoTokenizer.from_pretrained(model_name)

    print("Downloading model...")
    model = AutoModelForCausalLM.from_pretrained(
        model_name,
        torch_dtype=torch.float16 if torch.cuda.is_available() else torch.float32,
        device_map='auto' if torch.cuda.is_available() else None
    )

    print("Model downloaded successfully!")

if __name__ == "__main__":
    if len(sys.argv) != 2:
        print("Usage: python download_model.py <model_name>")
        sys.exit(1)
    
    model_name = sys.argv[1]
    download_model(model_name)