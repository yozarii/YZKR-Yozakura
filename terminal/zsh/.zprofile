# Loads your own .zprofile.
() { local ours=$ZDOTDIR; ZDOTDIR=$YZKR_USER_ZDOTDIR; [[ -r $ZDOTDIR/.zprofile ]] && source $ZDOTDIR/.zprofile; ZDOTDIR=$ours }
