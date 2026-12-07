# Loads your own .zshenv.
() { local ours=$ZDOTDIR; ZDOTDIR=$YZKR_USER_ZDOTDIR; [[ -r $ZDOTDIR/.zshenv ]] && source $ZDOTDIR/.zshenv; ZDOTDIR=$ours }
